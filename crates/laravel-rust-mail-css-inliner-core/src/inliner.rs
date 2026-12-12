//! Core HTML email CSS inliner built on `css-inline`.

use std::borrow::Cow;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use css_inline::{CSSInliner, InlineOptions};

use crate::error::{Error, sanitize_href};
use crate::links::extract_stylesheet_links;
use crate::loader::{
    StylesheetLoader, canonicalize_allowed_dir, is_remote_or_scheme_href, read_configured_css_file,
    resolve_allowed_link,
};

/// Default maximum HTML input size in bytes (2 MiB).
pub const DEFAULT_MAX_HTML_BYTES: usize = 2 * 1024 * 1024;

/// Default maximum combined CSS size in bytes across configured files, `<link>` tags, and extra CSS
/// (1 MiB).
pub const DEFAULT_MAX_CSS_BYTES: usize = 1024 * 1024;

/// Default maximum number of `<link rel="stylesheet">` tags allowed per HTML document.
pub const DEFAULT_MAX_LINK_TAGS: usize = 32;

/// How [`CssInliner`] handles `<link rel="stylesheet">` tags found in HTML documents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum LinkPolicy {
    /// Resolve stylesheet links only against explicitly configured allowed directories (or a
    /// custom [`StylesheetLoader`]), and fail closed with an error if any link is remote or
    /// disallowed.
    ///
    /// This is the default policy.
    #[default]
    Reject,

    /// Do not load `<link rel="stylesheet">` tags from disk or network, and leave them untouched
    /// in the serialized HTML output.
    ///
    /// Configured CSS files and `<style>` blocks are still inlined.
    Ignore,
}

/// Options controlling HTML/CSS inlining behaviour and resource bounds.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct InlinerOptions {
    /// Keep `<style>` tags in the output after inlining (default `true`, matching PHP so `@media`
    /// queries remain active in email clients).
    pub keep_style_tags: bool,
    /// Keep `<link rel="stylesheet">` tags in the output after inlining (default `false`, matching
    /// PHP which strips inlined stylesheet links). Forced to `true` when
    /// [`link_policy`](Self::link_policy) is [`LinkPolicy::Ignore`].
    pub keep_link_tags: bool,
    /// Keep `class` attributes on HTML elements (default `true`).
    pub keep_classes: bool,
    /// Keep `id` attributes on HTML elements (default `true`).
    pub keep_ids: bool,
    /// Remove trailing semicolons and spaces between properties and values (default `false`).
    pub minify_css: bool,
    /// Maximum byte length of input HTML (default [`DEFAULT_MAX_HTML_BYTES`]).
    pub max_html_bytes: usize,
    /// Maximum combined byte length of CSS from configured files, `<link>` stylesheets, and
    /// per-call extra CSS (default [`DEFAULT_MAX_CSS_BYTES`]).
    pub max_css_bytes: usize,
    /// Maximum number of `<link rel="stylesheet">` tags processed per document (default
    /// [`DEFAULT_MAX_LINK_TAGS`]).
    pub max_link_tags: usize,
    /// Policy for `<link rel="stylesheet">` tags (default [`LinkPolicy::Reject`]).
    pub link_policy: LinkPolicy,
}

impl Default for InlinerOptions {
    fn default() -> Self {
        Self {
            keep_style_tags: true,
            keep_link_tags: false,
            keep_classes: true,
            keep_ids: true,
            minify_css: false,
            max_html_bytes: DEFAULT_MAX_HTML_BYTES,
            max_css_bytes: DEFAULT_MAX_CSS_BYTES,
            max_link_tags: DEFAULT_MAX_LINK_TAGS,
            link_policy: LinkPolicy::Reject,
        }
    }
}

struct Inner {
    configured_css: String,
    allowed_link_dirs: Vec<PathBuf>,
    loader: Option<Arc<dyn StylesheetLoader>>,
    options: InlinerOptions,
}

/// Framework-free HTML email CSS inliner.
///
/// Mirrors the inlining core of PHP `Fedeisas\LaravelMailCssInliner\CssInlinerPlugin`:
/// inlines rules from `<style>` blocks, explicitly configured CSS files, and (when opted in)
/// allowed `<link rel="stylesheet">` tags into HTML `style` attributes.
///
/// Cheap to clone (`Arc`-backed) and safe to share across threads (`Send + Sync`).
///
/// ```
/// use laravel_rust_mail_css_inliner_core::CssInliner;
///
/// let inliner = CssInliner::new();
/// let html = "<html><head><style>h1 { color: #000; }</style></head><body><h1>Hi</h1></body></html>";
/// let out = inliner.inline(html)?;
/// assert!(out.contains("style=\"color: #000;\""));
/// # Ok::<(), laravel_rust_mail_css_inliner_core::Error>(())
/// ```
#[derive(Clone)]
pub struct CssInliner {
    inner: Arc<Inner>,
}

impl fmt::Debug for CssInliner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CssInliner")
            .field("configured_css_bytes", &self.inner.configured_css.len())
            .field("allowed_link_dirs_count", &self.inner.allowed_link_dirs.len())
            .field("has_custom_loader", &self.inner.loader.is_some())
            .field("options", &self.inner.options)
            .finish()
    }
}

impl Default for CssInliner {
    fn default() -> Self {
        Self::new()
    }
}

impl CssInliner {
    /// Creates a new inliner with default options, no configured CSS files, and no allowed
    /// `<link>` directories.
    #[must_use]
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Inner {
                configured_css: String::new(),
                allowed_link_dirs: Vec::new(),
                loader: None,
                options: InlinerOptions::default(),
            }),
        }
    }

    /// Starts a [`CssInlinerBuilder`] to configure CSS files, allowed link directories, custom
    /// loaders, and limits.
    #[must_use]
    pub fn builder() -> CssInlinerBuilder {
        CssInlinerBuilder::default()
    }

    /// Creates an inliner with the given CSS files always included.
    ///
    /// PHP equivalent: `new CssInlinerPlugin($filesToInline)`.
    ///
    /// # Errors
    ///
    /// Fails if any file path is invalid, unreadable, not a regular file, not UTF-8, or if the
    /// combined CSS exceeds [`DEFAULT_MAX_CSS_BYTES`].
    pub fn from_css_files<I, P>(files: I) -> Result<Self, Error>
    where
        I: IntoIterator<Item = P>,
        P: Into<PathBuf>,
    {
        Self::builder().css_files(files).build()
    }

    /// Returns the active [`InlinerOptions`].
    #[must_use]
    pub fn options(&self) -> &InlinerOptions {
        &self.inner.options
    }

    /// Returns the pre-loaded CSS concatenated from configured files and CSS snippets.
    #[must_use]
    pub fn configured_css(&self) -> &str {
        &self.inner.configured_css
    }

    /// Inlines CSS from `<style>` blocks, configured CSS files, and allowed `<link rel="stylesheet">`
    /// tags into `html`.
    ///
    /// Empty input returns an empty string without error.
    ///
    /// # Errors
    ///
    /// Fails if `html` exceeds `max_html_bytes`, contains too many stylesheet links, references a
    /// disallowed or remote stylesheet under [`LinkPolicy::Reject`], exceeds `max_css_bytes`, or
    /// fails in the underlying inlining engine.
    pub fn inline(&self, html: &str) -> Result<String, Error> {
        self.inline_with_css(html, "")
    }

    /// Inlines CSS into `html` with an additional caller-supplied CSS string appended after
    /// configured files and `<link>` stylesheets.
    ///
    /// # Errors
    ///
    /// Same as [`inline`](Self::inline), plus [`Error::CssTooLarge`] if adding `extra_css` exceeds
    /// `max_css_bytes`.
    pub fn inline_with_css(&self, html: &str, extra_css: &str) -> Result<String, Error> {
        let options = &self.inner.options;

        if html.len() > options.max_html_bytes {
            return Err(Error::HtmlTooLarge {
                actual: html.len(),
                limit: options.max_html_bytes,
            });
        }

        if html.is_empty() {
            return Ok(String::new());
        }

        let mut total_css_bytes = self.inner.configured_css.len();
        if total_css_bytes > options.max_css_bytes {
            return Err(Error::CssTooLarge {
                actual: total_css_bytes,
                limit: options.max_css_bytes,
            });
        }

        let mut linked_css = String::new();
        let keep_link_tags = match options.link_policy {
            LinkPolicy::Ignore => true,
            LinkPolicy::Reject => {
                let links = extract_stylesheet_links(html, options.max_link_tags);
                if links.len() > options.max_link_tags {
                    return Err(Error::TooManyStylesheetLinks {
                        count: links.len(),
                        limit: options.max_link_tags,
                    });
                }

                for link in links {
                    let href = link.href.as_deref().unwrap_or("");
                    let css = self.load_link_stylesheet(href, total_css_bytes)?;
                    total_css_bytes = total_css_bytes.saturating_add(css.len());
                    if total_css_bytes > options.max_css_bytes {
                        return Err(Error::CssTooLarge {
                            actual: total_css_bytes,
                            limit: options.max_css_bytes,
                        });
                    }
                    if !linked_css.is_empty() {
                        linked_css.push('\n');
                    }
                    linked_css.push_str(&css);
                }

                options.keep_link_tags
            }
        };

        if !extra_css.is_empty() {
            total_css_bytes = total_css_bytes.saturating_add(extra_css.len());
            if total_css_bytes > options.max_css_bytes {
                return Err(Error::CssTooLarge {
                    actual: total_css_bytes,
                    limit: options.max_css_bytes,
                });
            }
        }

        // Preserve PHP precedence: <style> tags first, then configured CSS files, then <link> CSS
        // in document order, then any per-call extra CSS.
        let combined_extra = combine_extra_css(&self.inner.configured_css, &linked_css, extra_css);

        let inline_options = InlineOptions {
            inline_style_tags: true,
            keep_style_tags: options.keep_style_tags,
            keep_link_tags,
            keep_classes: options.keep_classes,
            keep_ids: options.keep_ids,
            minify_css: options.minify_css,
            // Never let css-inline touch the filesystem or network directly; all link resolution
            // happens above under our allowlist and size budgets.
            load_remote_stylesheets: false,
            extra_css: combined_extra.map(Cow::Owned),
            ..InlineOptions::default()
        };

        CSSInliner::new(inline_options)
            .inline(html)
            .map_err(|err| Error::Inline {
                message: err.to_string(),
            })
    }

    fn load_link_stylesheet(&self, href: &str, already_used: usize) -> Result<String, Error> {
        let max_css = self.inner.options.max_css_bytes;
        let remaining = max_css.saturating_sub(already_used);

        if let Some(loader) = &self.inner.loader {
            let trimmed = href.trim();
            if trimmed.is_empty() {
                return Err(Error::DisallowedStylesheetPath {
                    href: sanitize_href(href),
                });
            }
            let css = loader.load(trimmed, remaining)?;
            if css.len() > remaining {
                return Err(Error::CssTooLarge {
                    actual: already_used.saturating_add(css.len()),
                    limit: max_css,
                });
            }
            return Ok(css);
        }

        if is_remote_or_scheme_href(href.trim()) {
            return Err(Error::RemoteStylesheetDisabled {
                href: sanitize_href(href.trim()),
            });
        }

        resolve_allowed_link(href, &self.inner.allowed_link_dirs, already_used, max_css)
    }
}

fn combine_extra_css(configured: &str, linked: &str, per_call: &str) -> Option<String> {
    let parts: Vec<&str> = [configured, linked, per_call]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect();
    if parts.is_empty() {
        return None;
    }
    Some(parts.join("\n"))
}

enum CssSource {
    File(PathBuf),
    Raw(String),
}

/// Builder for [`CssInliner`].
///
/// ```
/// use laravel_rust_mail_css_inliner_core::CssInliner;
///
/// let inliner = CssInliner::builder()
///     .css("p { color: #333; }")
///     .keep_style_tags(true)
///     .build()?;
///
/// let out = inliner.inline("<html><body><p>Hello</p></body></html>")?;
/// assert!(out.contains("color: #333"));
/// # Ok::<(), laravel_rust_mail_css_inliner_core::Error>(())
/// ```
#[derive(Default)]
pub struct CssInlinerBuilder {
    sources: Vec<CssSource>,
    allowed_link_dirs: Vec<PathBuf>,
    loader: Option<Arc<dyn StylesheetLoader>>,
    options: InlinerOptions,
}

impl fmt::Debug for CssInlinerBuilder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CssInlinerBuilder")
            .field("sources_count", &self.sources.len())
            .field("allowed_link_dirs_count", &self.allowed_link_dirs.len())
            .field("has_custom_loader", &self.loader.is_some())
            .field("options", &self.options)
            .finish()
    }
}

impl CssInlinerBuilder {
    /// Adds a trusted CSS file path whose contents are always included during inlining.
    ///
    /// PHP equivalent: an entry in `config('css-inliner.css-files')`.
    #[must_use]
    pub fn css_file(mut self, path: impl Into<PathBuf>) -> Self {
        self.sources.push(CssSource::File(path.into()));
        self
    }

    /// Adds multiple trusted CSS file paths in order.
    #[must_use]
    pub fn css_files<I, P>(mut self, paths: I) -> Self
    where
        I: IntoIterator<Item = P>,
        P: Into<PathBuf>,
    {
        self.sources
            .extend(paths.into_iter().map(|p| CssSource::File(p.into())));
        self
    }

    /// Adds raw CSS text directly without reading from disk.
    #[must_use]
    pub fn css(mut self, css: impl Into<String>) -> Self {
        self.sources.push(CssSource::Raw(css.into()));
        self
    }

    /// Adds a directory under which `<link rel="stylesheet" href="...">` relative paths may be
    /// resolved.
    ///
    /// Directories are canonicalized on [`build`](Self::build); symlinks and `..` paths escaping
    /// the directory are rejected.
    #[must_use]
    pub fn allowed_link_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.allowed_link_dirs.push(dir.into());
        self
    }

    /// Adds multiple allowed link directories.
    #[must_use]
    pub fn allowed_link_dirs<I, P>(mut self, dirs: I) -> Self
    where
        I: IntoIterator<Item = P>,
        P: Into<PathBuf>,
    {
        self.allowed_link_dirs.extend(dirs.into_iter().map(Into::into));
        self
    }

    /// Installs a custom [`StylesheetLoader`] for `<link rel="stylesheet">` tags.
    #[must_use]
    pub fn stylesheet_loader(mut self, loader: Arc<dyn StylesheetLoader>) -> Self {
        self.loader = Some(loader);
        self
    }

    /// Replaces the entire [`InlinerOptions`] struct.
    #[must_use]
    pub fn options(mut self, options: InlinerOptions) -> Self {
        self.options = options;
        self
    }

    /// Sets the [`LinkPolicy`].
    #[must_use]
    pub fn link_policy(mut self, policy: LinkPolicy) -> Self {
        self.options.link_policy = policy;
        self
    }

    /// Sets whether `<style>` tags are kept in the output (default `true`).
    #[must_use]
    pub fn keep_style_tags(mut self, keep: bool) -> Self {
        self.options.keep_style_tags = keep;
        self
    }

    /// Sets whether `<link rel="stylesheet">` tags are kept in the output (default `false`).
    #[must_use]
    pub fn keep_link_tags(mut self, keep: bool) -> Self {
        self.options.keep_link_tags = keep;
        self
    }

    /// Sets whether `class` attributes are kept on HTML elements (default `true`).
    #[must_use]
    pub fn keep_classes(mut self, keep: bool) -> Self {
        self.options.keep_classes = keep;
        self
    }

    /// Sets whether `id` attributes are kept on HTML elements (default `true`).
    #[must_use]
    pub fn keep_ids(mut self, keep: bool) -> Self {
        self.options.keep_ids = keep;
        self
    }

    /// Sets whether inlined CSS declarations are minified (default `false`).
    #[must_use]
    pub fn minify_css(mut self, minify: bool) -> Self {
        self.options.minify_css = minify;
        self
    }

    /// Sets the maximum HTML input byte length.
    #[must_use]
    pub fn max_html_bytes(mut self, bytes: usize) -> Self {
        self.options.max_html_bytes = bytes;
        self
    }

    /// Sets the maximum combined CSS byte length.
    #[must_use]
    pub fn max_css_bytes(mut self, bytes: usize) -> Self {
        self.options.max_css_bytes = bytes;
        self
    }

    /// Sets the maximum number of `<link rel="stylesheet">` tags allowed per document.
    #[must_use]
    pub fn max_link_tags(mut self, limit: usize) -> Self {
        self.options.max_link_tags = limit;
        self
    }

    /// Validates configured directories, reads configured CSS files within `max_css_bytes`, and
    /// constructs the [`CssInliner`].
    ///
    /// # Errors
    ///
    /// Fails if any configured CSS file or allowed directory is invalid or unreadable, or if
    /// combined configured CSS exceeds [`InlinerOptions::max_css_bytes`].
    pub fn build(self) -> Result<CssInliner, Error> {
        let max_css = self.options.max_css_bytes;
        let mut configured_css = String::new();

        for source in self.sources {
            let chunk = match source {
                CssSource::File(path) => read_configured_css_file(&path, configured_css.len(), max_css)?,
                CssSource::Raw(css) => {
                    let next = configured_css.len().saturating_add(css.len());
                    if next > max_css {
                        return Err(Error::CssTooLarge {
                            actual: next,
                            limit: max_css,
                        });
                    }
                    css
                }
            };
            if !chunk.is_empty() {
                if !configured_css.is_empty() {
                    configured_css.push('\n');
                }
                configured_css.push_str(&chunk);
                if configured_css.len() > max_css {
                    return Err(Error::CssTooLarge {
                        actual: configured_css.len(),
                        limit: max_css,
                    });
                }
            }
        }

        let mut canonical_dirs = Vec::with_capacity(self.allowed_link_dirs.len());
        for dir in self.allowed_link_dirs {
            canonical_dirs.push(canonicalize_allowed_dir(&dir)?);
        }

        Ok(CssInliner {
            inner: Arc::new(Inner {
                configured_css,
                allowed_link_dirs: canonical_dirs,
                loader: self.loader,
                options: self.options,
            }),
        })
    }
}
