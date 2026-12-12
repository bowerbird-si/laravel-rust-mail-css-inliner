//! Typed errors for HTML email CSS inlining.

use std::fmt;

/// Maximum number of characters included from an untrusted `href` in error messages.
const MAX_HREF_PREVIEW: usize = 96;

/// Sanitizes an untrusted stylesheet `href` for inclusion in error values:
/// strips userinfo, query strings, and fragments from URLs, removes control characters,
/// and truncates overly long values so logs never carry credentials, signed tokens, or
/// unbounded untrusted strings.
pub(crate) fn sanitize_href(href: &str) -> String {
    let trimmed = href.trim();
    // Strip query string and fragment first so signed tokens never leak into diagnostics.
    let without_query = trimmed.split(['?', '#']).next().unwrap_or(trimmed);
    // Strip URL userinfo (`scheme://user:pass@host/...` -> `scheme://[redacted]@host/...`).
    let redacted = if let Some(scheme_end) = without_query.find("://") {
        let after_scheme = &without_query[scheme_end + 3..];
        let authority_end = after_scheme.find('/').unwrap_or(after_scheme.len());
        let authority = &after_scheme[..authority_end];
        if let Some(at_pos) = authority.rfind('@') {
            format!(
                "{}://[redacted]@{}",
                &without_query[..scheme_end],
                &after_scheme[at_pos + 1..]
            )
        } else {
            without_query.to_owned()
        }
    } else if let Some(after_slashes) = without_query.strip_prefix("//") {
        let authority_end = after_slashes.find('/').unwrap_or(after_slashes.len());
        let authority = &after_slashes[..authority_end];
        if let Some(at_pos) = authority.rfind('@') {
            format!("//[redacted]@{}", &after_slashes[at_pos + 1..])
        } else {
            without_query.to_owned()
        }
    } else {
        without_query.to_owned()
    };

    let mut out = String::with_capacity(redacted.len().min(MAX_HREF_PREVIEW));
    let mut chars = redacted.chars();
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

    /// The serialized HTML output exceeded [`InlinerOptions::max_output_bytes`](crate::InlinerOptions::max_output_bytes).
    #[error("inlined HTML output exceeds limit ({limit} bytes)")]
    OutputTooLarge {
        /// Configured maximum serialized output byte length.
        limit: usize,
    },

    /// HTML element nesting depth exceeded [`InlinerOptions::max_nesting_depth`](crate::InlinerOptions::max_nesting_depth).
    #[error("HTML nesting depth ({depth}) exceeds limit ({limit})")]
    HtmlNestingTooDeep {
        /// Maximum element nesting depth encountered.
        depth: usize,
        /// Configured maximum nesting depth.
        limit: usize,
    },

    /// HTML element count exceeded [`InlinerOptions::max_elements`](crate::InlinerOptions::max_elements).
    #[error("HTML element count ({count}) exceeds limit ({limit})")]
    TooManyHtmlElements {
        /// Number of elements encountered.
        count: usize,
        /// Configured maximum element count.
        limit: usize,
    },

    /// A single HTML tag had more attributes than
    /// [`InlinerOptions::max_attributes_per_tag`](crate::InlinerOptions::max_attributes_per_tag).
    #[error("HTML tag attribute count ({count}) exceeds limit ({limit})")]
    TooManyTagAttributes {
        /// Number of attributes on the offending tag.
        count: usize,
        /// Configured maximum attributes per tag.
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

    /// CSS rules across `<style>` blocks and external CSS exceeded
    /// [`InlinerOptions::max_css_rules`](crate::InlinerOptions::max_css_rules).
    #[error("CSS rule count ({count}) exceeds limit ({limit})")]
    TooManyCssRules {
        /// Number of CSS rules/selectors encountered.
        count: usize,
        /// Configured maximum rule count.
        limit: usize,
    },

    /// CSS declarations across `<style>` blocks, external CSS, and inline styles exceeded
    /// [`InlinerOptions::max_css_declarations`](crate::InlinerOptions::max_css_declarations).
    #[error("CSS declaration count ({count}) exceeds limit ({limit})")]
    TooManyCssDeclarations {
        /// Number of CSS declarations encountered.
        count: usize,
        /// Configured maximum declaration count.
        limit: usize,
    },

    /// A CSS declaration contained an unsafe property name (such as a decoded quote or HTML
    /// delimiter) that cannot be safely serialized inside an HTML `style` attribute.
    #[error("unsafe CSS property name rejected")]
    UnsafeCssPropertyName,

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
        /// Label for the failing stylesheet path.
        path: String,
        /// Underlying I/O error.
        #[source]
        source: std::io::Error,
    },

    /// A stylesheet file was not valid UTF-8.
    #[error("stylesheet `{path}` is not valid UTF-8")]
    InvalidUtf8 {
        /// Label for the failing stylesheet path.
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

    /// The underlying CSS inlining engine failed or post-inlining safety verification failed.
    #[error("CSS inlining failed: {message}")]
    Inline {
        /// Error description.
        message: String,
    },
}

impl Error {
    /// Constructs an [`Error::Loader`] value for custom [`StylesheetLoader`](crate::StylesheetLoader)
    /// implementations.
    #[must_use]
    pub fn loader(href: &str, message: impl fmt::Display) -> Self {
        Self::Loader {
            href: sanitize_href(href),
            message: message.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::sanitize_href;

    #[test]
    fn sanitize_href_strips_userinfo_query_and_fragment() {
        assert_eq!(
            sanitize_href("https://user:secret@example.test/style.css?token=abc#top"),
            "https://[redacted]@example.test/style.css"
        );
        assert_eq!(
            sanitize_href("//user:pass@cdn.example.test/a.css?sig=1"),
            "//[redacted]@cdn.example.test/a.css"
        );
        assert_eq!(sanitize_href("css/base.css?v=123"), "css/base.css");
    }
}
