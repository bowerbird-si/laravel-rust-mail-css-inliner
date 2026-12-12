//! Typed errors for HTML email CSS inlining.

use std::fmt;

/// Maximum number of characters included from an untrusted `href` in error messages.
const MAX_HREF_PREVIEW: usize = 128;

/// Sanitizes an untrusted stylesheet `href` for inclusion in error values: removes control
/// characters and truncates overly long values so logs stay bounded.
pub(crate) fn sanitize_href(href: &str) -> String {
    let mut out = String::with_capacity(href.len().min(MAX_HREF_PREVIEW));
    let mut chars = href.chars();
    for ch in chars.by_ref().take(MAX_HREF_PREVIEW) {
        if ch.is_control() {
            out.push_str(&ch.escape_default().to_string());
        } else {
            out.push(ch);
        }
    }
    if chars.next().is_some() {
        out.push_str("...");
    }
    out
}

/// Errors returned while configuring or running [`CssInliner`](crate::CssInliner).
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The input HTML exceeded [`InlinerOptions::max_html_bytes`](crate::InlinerOptions::max_html_bytes).
    #[error("HTML input size ({actual} bytes) exceeds limit ({limit} bytes)")]
    HtmlTooLarge {
        /// Actual byte length of the input HTML.
        actual: usize,
        /// Configured maximum byte length.
        limit: usize,
    },

    /// Combined CSS from configured files, `<link>` stylesheets, or extra CSS exceeded
    /// [`InlinerOptions::max_css_bytes`](crate::InlinerOptions::max_css_bytes).
    #[error("CSS size ({actual} bytes) exceeds limit ({limit} bytes)")]
    CssTooLarge {
        /// Actual (or lower-bound) byte length of CSS.
        actual: usize,
        /// Configured maximum byte length.
        limit: usize,
    },

    /// The HTML document contained more `<link rel="stylesheet">` tags than
    /// [`InlinerOptions::max_link_tags`](crate::InlinerOptions::max_link_tags).
    #[error("document contains {count} stylesheet link tags, exceeding limit ({limit})")]
    TooManyStylesheetLinks {
        /// Number of stylesheet link tags encountered.
        count: usize,
        /// Configured maximum link tag count.
        limit: usize,
    },

    /// A `<link rel="stylesheet">` tag referenced a remote or scheme-qualified URL while remote
    /// stylesheet fetching is disabled.
    #[error("remote stylesheet loading is disabled for href `{href}`")]
    RemoteStylesheetDisabled {
        /// Sanitized `href` from the `<link>` tag.
        href: String,
    },

    /// A `<link rel="stylesheet">` tag pointed to an invalid path, a path outside configured
    /// allowed directories, or a missing/non-regular file.
    #[error("stylesheet link path `{href}` is not allowed")]
    DisallowedStylesheetPath {
        /// Sanitized `href` from the `<link>` tag.
        href: String,
    },

    /// A configured CSS file path or allowed directory path was invalid (for example empty,
    /// containing a NUL byte, or not a regular file / directory).
    #[error("invalid stylesheet configuration path: {message}")]
    InvalidConfigPath {
        /// Human-readable reason without exposing file contents.
        message: String,
    },

    /// Reading a configured CSS file or allowed directory failed.
    #[error("failed to read stylesheet `{path}`: {source}")]
    Io {
        /// Configured path (never a resolved symlink target outside configuration).
        path: String,
        /// Underlying I/O error.
        #[source]
        source: std::io::Error,
    },

    /// A stylesheet file was not valid UTF-8.
    #[error("stylesheet `{path}` is not valid UTF-8")]
    InvalidUtf8 {
        /// Configured or sanitized path.
        path: String,
    },

    /// A custom [`StylesheetLoader`](crate::StylesheetLoader) returned an error.
    #[error("stylesheet loader failed for `{href}`: {message}")]
    Loader {
        /// Sanitized `href` passed to the loader.
        href: String,
        /// Failure reason reported by the loader.
        message: String,
    },

    /// The underlying CSS inlining engine failed to process the HTML document.
    #[error("CSS inlining failed: {message}")]
    Inline {
        /// Error description from the inlining engine.
        message: String,
    },
}

impl Error {
    /// Constructs a [`Error::Loader`] value for custom [`StylesheetLoader`](crate::StylesheetLoader)
    /// implementations.
    #[must_use]
    pub fn loader(href: &str, message: impl fmt::Display) -> Self {
        Self::Loader {
            href: sanitize_href(href),
            message: message.to_string(),
        }
    }
}
