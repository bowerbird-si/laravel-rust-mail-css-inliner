//! Configuration section for `laravel-rust-mail-css-inliner`.
//!
//! PHP equivalent: `config/css-inliner.php` (`css-inliner.css-files`, default `[]`).

use std::fmt;
use std::path::PathBuf;

use laravel::config::Section;
use laravel_rust_mail_css_inliner_core::{
    CssInliner, DEFAULT_MAX_ATTRIBUTES_PER_TAG, DEFAULT_MAX_CSS_BYTES, DEFAULT_MAX_CSS_DECLARATIONS,
    DEFAULT_MAX_CSS_RULES, DEFAULT_MAX_ELEMENTS, DEFAULT_MAX_HTML_BYTES, DEFAULT_MAX_LINK_TAGS,
    DEFAULT_MAX_NESTING_DEPTH, DEFAULT_MAX_OUTPUT_BYTES, Error, InlinerOptions, LinkPolicy,
};

/// Configuration for the mail CSS inliner, read from the environment and customizable via
/// `ApplicationBuilder::with_config`.
///
/// PHP equivalent: `config/css-inliner.php` (`css-inliner.css-files`, default `[]`).
///
/// [`fmt::Debug`] summarizes configured path lists by count rather than printing filesystem paths.
///
/// ```
/// use laravel::Application;
/// use laravel_rust_mail_css_inliner::{MailCssInlinerConfig, MailCssInlinerServiceProvider};
///
/// let _builder = Application::configure()
///     .with_providers(|providers| {
///         providers.add(MailCssInlinerServiceProvider::new());
///     })
///     .with_config(|config, _env| {
///         config
///             .section_mut::<MailCssInlinerConfig>()
///             .css_file("resources/css/mail.css");
///     });
/// ```
#[derive(Clone, Section)]
#[non_exhaustive]
pub struct MailCssInlinerConfig {
    /// CSS file paths read from `MAIL_CSS_INLINER_CSS_FILES` (comma-separated).
    ///
    /// PHP equivalent: `config('css-inliner.css-files')`, default `[]`.
    #[env("MAIL_CSS_INLINER_CSS_FILES", separator = ",", default = Vec::new())]
    pub css_files: Vec<String>,
    /// Additional CSS files added in code via [`css_file`](Self::css_file).
    pub extra_css_files: Vec<PathBuf>,
    /// Allowed directories for `<link rel="stylesheet" href="...">` resolution, read from
    /// `MAIL_CSS_INLINER_ALLOWED_LINK_DIRS` (comma-separated). Default `[]` (disabled).
    #[env("MAIL_CSS_INLINER_ALLOWED_LINK_DIRS", separator = ",", default = Vec::new())]
    pub allowed_link_dirs: Vec<String>,
    /// Additional allowed link directories added in code via
    /// [`allowed_link_dir`](Self::allowed_link_dir).
    pub extra_allowed_link_dirs: Vec<PathBuf>,
    /// Keep `<style>` tags in the output after inlining (`MAIL_CSS_INLINER_KEEP_STYLE_TAGS`,
    /// default `true`).
    #[env("MAIL_CSS_INLINER_KEEP_STYLE_TAGS", default = true)]
    pub keep_style_tags: bool,
    /// Keep `<link rel="stylesheet">` tags in the output (`MAIL_CSS_INLINER_KEEP_LINK_TAGS`,
    /// default `false`).
    #[env("MAIL_CSS_INLINER_KEEP_LINK_TAGS", default = false)]
    pub keep_link_tags: bool,
    /// Keep `class` attributes on HTML elements (`MAIL_CSS_INLINER_KEEP_CLASSES`, default `true`).
    #[env("MAIL_CSS_INLINER_KEEP_CLASSES", default = true)]
    pub keep_classes: bool,
    /// Keep `id` attributes on HTML elements (`MAIL_CSS_INLINER_KEEP_IDS`, default `true`).
    #[env("MAIL_CSS_INLINER_KEEP_IDS", default = true)]
    pub keep_ids: bool,
    /// Minify inlined CSS declarations (`MAIL_CSS_INLINER_MINIFY_CSS`, default `false`).
    #[env("MAIL_CSS_INLINER_MINIFY_CSS", default = false)]
    pub minify_css: bool,
    /// Maximum HTML input byte length (`MAIL_CSS_INLINER_MAX_HTML_BYTES`, default 2 MiB).
    #[env("MAIL_CSS_INLINER_MAX_HTML_BYTES", default = DEFAULT_MAX_HTML_BYTES)]
    pub max_html_bytes: usize,
    /// Maximum serialized HTML output byte length (`MAIL_CSS_INLINER_MAX_OUTPUT_BYTES`, default
    /// 4 MiB).
    #[env("MAIL_CSS_INLINER_MAX_OUTPUT_BYTES", default = DEFAULT_MAX_OUTPUT_BYTES)]
    pub max_output_bytes: usize,
    /// Maximum combined CSS byte length (`MAIL_CSS_INLINER_MAX_CSS_BYTES`, default 1 MiB).
    #[env("MAIL_CSS_INLINER_MAX_CSS_BYTES", default = DEFAULT_MAX_CSS_BYTES)]
    pub max_css_bytes: usize,
    /// Maximum `<link rel="stylesheet">` tags per document (`MAIL_CSS_INLINER_MAX_LINK_TAGS`,
    /// default 32).
    #[env("MAIL_CSS_INLINER_MAX_LINK_TAGS", default = DEFAULT_MAX_LINK_TAGS)]
    pub max_link_tags: usize,
    /// Maximum HTML nesting depth (`MAIL_CSS_INLINER_MAX_NESTING_DEPTH`, default 128).
    #[env("MAIL_CSS_INLINER_MAX_NESTING_DEPTH", default = DEFAULT_MAX_NESTING_DEPTH)]
    pub max_nesting_depth: usize,
    /// Maximum HTML elements per document (`MAIL_CSS_INLINER_MAX_ELEMENTS`, default 10,000).
    #[env("MAIL_CSS_INLINER_MAX_ELEMENTS", default = DEFAULT_MAX_ELEMENTS)]
    pub max_elements: usize,
    /// Maximum attributes per HTML start tag (`MAIL_CSS_INLINER_MAX_ATTRIBUTES_PER_TAG`, default
    /// 128).
    #[env(
        "MAIL_CSS_INLINER_MAX_ATTRIBUTES_PER_TAG",
        default = DEFAULT_MAX_ATTRIBUTES_PER_TAG
    )]
    pub max_attributes_per_tag: usize,
    /// Maximum CSS rules/selectors across all sources (`MAIL_CSS_INLINER_MAX_CSS_RULES`, default
    /// 2,000).
    #[env("MAIL_CSS_INLINER_MAX_CSS_RULES", default = DEFAULT_MAX_CSS_RULES)]
    pub max_css_rules: usize,
    /// Maximum CSS declarations across all sources (`MAIL_CSS_INLINER_MAX_CSS_DECLARATIONS`,
    /// default 10,000).
    #[env(
        "MAIL_CSS_INLINER_MAX_CSS_DECLARATIONS",
        default = DEFAULT_MAX_CSS_DECLARATIONS
    )]
    pub max_css_declarations: usize,
    /// How `<link rel="stylesheet">` tags are handled (default [`LinkPolicy::Reject`]).
    pub link_policy: LinkPolicy,
}

impl fmt::Debug for MailCssInlinerConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MailCssInlinerConfig")
            .field("css_files_count", &self.all_css_files().len())
            .field("allowed_link_dirs_count", &self.all_allowed_link_dirs().len())
            .field("keep_style_tags", &self.keep_style_tags)
            .field("keep_link_tags", &self.keep_link_tags)
            .field("keep_classes", &self.keep_classes)
            .field("keep_ids", &self.keep_ids)
            .field("minify_css", &self.minify_css)
            .field("max_html_bytes", &self.max_html_bytes)
            .field("max_output_bytes", &self.max_output_bytes)
            .field("max_css_bytes", &self.max_css_bytes)
            .field("max_link_tags", &self.max_link_tags)
            .field("max_nesting_depth", &self.max_nesting_depth)
            .field("max_elements", &self.max_elements)
            .field("max_attributes_per_tag", &self.max_attributes_per_tag)
            .field("max_css_rules", &self.max_css_rules)
            .field("max_css_declarations", &self.max_css_declarations)
            .field("link_policy", &self.link_policy)
            .finish()
    }
}

impl MailCssInlinerConfig {
    /// Adds a trusted CSS file path whose contents are always included during inlining.
    ///
    /// PHP equivalent: adding an entry to `config('css-inliner.css-files')`.
    pub fn css_file(&mut self, path: impl Into<PathBuf>) -> &mut Self {
        self.extra_css_files.push(path.into());
        self
    }

    /// Adds a directory under which `<link rel="stylesheet" href="...">` paths may resolve.
    pub fn allowed_link_dir(&mut self, dir: impl Into<PathBuf>) -> &mut Self {
        self.extra_allowed_link_dirs.push(dir.into());
        self
    }

    /// Sets the [`LinkPolicy`] used for `<link rel="stylesheet">` tags.
    pub fn link_policy(&mut self, policy: LinkPolicy) -> &mut Self {
        self.link_policy = policy;
        self
    }

    /// Returns all configured CSS file paths in order (environment entries followed by entries
    /// added via [`css_file`](Self::css_file)).
    #[must_use]
    pub fn all_css_files(&self) -> Vec<PathBuf> {
        let mut files: Vec<PathBuf> = self
            .css_files
            .iter()
            .map(|entry| entry.trim())
            .filter(|entry| !entry.is_empty())
            .map(PathBuf::from)
            .collect();
        files.extend(self.extra_css_files.iter().cloned());
        files
    }

    /// Returns all configured allowed link directories in order.
    #[must_use]
    pub fn all_allowed_link_dirs(&self) -> Vec<PathBuf> {
        let mut dirs: Vec<PathBuf> = self
            .allowed_link_dirs
            .iter()
            .map(|entry| entry.trim())
            .filter(|entry| !entry.is_empty())
            .map(PathBuf::from)
            .collect();
        dirs.extend(self.extra_allowed_link_dirs.iter().cloned());
        dirs
    }

    /// Converts these settings into core [`InlinerOptions`].
    #[must_use]
    pub fn to_options(&self) -> InlinerOptions {
        let mut options = InlinerOptions::default();
        options.keep_style_tags = self.keep_style_tags;
        options.keep_link_tags = self.keep_link_tags;
        options.keep_classes = self.keep_classes;
        options.keep_ids = self.keep_ids;
        options.minify_css = self.minify_css;
        options.max_html_bytes = self.max_html_bytes;
        options.max_output_bytes = self.max_output_bytes;
        options.max_css_bytes = self.max_css_bytes;
        options.max_link_tags = self.max_link_tags;
        options.max_nesting_depth = self.max_nesting_depth;
        options.max_elements = self.max_elements;
        options.max_attributes_per_tag = self.max_attributes_per_tag;
        options.max_css_rules = self.max_css_rules;
        options.max_css_declarations = self.max_css_declarations;
        options.link_policy = self.link_policy;
        options
    }

    /// Validates bounds and configured paths.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError`] if size/depth/count limits are zero or a configured path is empty
    /// or contains a NUL byte.
    pub fn validate(&self) -> Result<(), ConfigError> {
        let nonzero_checks = [
            (self.max_html_bytes, "MAIL_CSS_INLINER_MAX_HTML_BYTES"),
            (self.max_output_bytes, "MAIL_CSS_INLINER_MAX_OUTPUT_BYTES"),
            (self.max_css_bytes, "MAIL_CSS_INLINER_MAX_CSS_BYTES"),
            (self.max_nesting_depth, "MAIL_CSS_INLINER_MAX_NESTING_DEPTH"),
            (self.max_elements, "MAIL_CSS_INLINER_MAX_ELEMENTS"),
            (
                self.max_attributes_per_tag,
                "MAIL_CSS_INLINER_MAX_ATTRIBUTES_PER_TAG",
            ),
            (self.max_css_rules, "MAIL_CSS_INLINER_MAX_CSS_RULES"),
            (self.max_css_declarations, "MAIL_CSS_INLINER_MAX_CSS_DECLARATIONS"),
        ];
        for (value, name) in nonzero_checks {
            if value == 0 {
                return Err(ConfigError(format!("{name} must be greater than zero")));
            }
        }
        for path in &self.extra_css_files {
            if path.as_os_str().is_empty() || path.to_string_lossy().contains('\0') {
                return Err(ConfigError(
                    "configured CSS file path must be non-empty and contain no NUL bytes".to_owned(),
                ));
            }
        }
        for dir in &self.extra_allowed_link_dirs {
            if dir.as_os_str().is_empty() || dir.to_string_lossy().contains('\0') {
                return Err(ConfigError(
                    "configured allowed link directory must be non-empty and contain no NUL bytes".to_owned(),
                ));
            }
        }
        Ok(())
    }

    /// Builds a [`CssInliner`] from this configuration.
    ///
    /// # Errors
    ///
    /// Returns [`Error`] if any configured CSS file or allowed link directory is unreadable or
    /// invalid, or if the combined configured CSS exceeds [`max_css_bytes`](Self::max_css_bytes).
    pub fn build_inliner(&self) -> Result<CssInliner, Error> {
        CssInliner::builder()
            .options(self.to_options())
            .css_files(self.all_css_files())
            .allowed_link_dirs(self.all_allowed_link_dirs())
            .build()
    }
}

/// Invalid configuration in [`MailCssInlinerConfig`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
#[non_exhaustive]
pub struct ConfigError(String);
