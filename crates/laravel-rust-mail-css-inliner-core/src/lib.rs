//! Rust port of [`fedeisas/laravel-mail-css-inliner`](https://github.com/fedeisas/laravel-mail-css-inliner):
//! framework-free HTML email CSS inliner core. Community package, not affiliated with Laravel.
//!
//! Inlines CSS from `<style>` blocks, explicitly configured CSS files, and opt-in allowlisted
//! `<link rel="stylesheet">` tags into HTML `style` attributes.
//!
//! ```
//! use laravel_rust_mail_css_inliner_core::CssInliner;
//!
//! let inliner = CssInliner::builder()
//!     .css("h1 { font-size: 24px; color: #000; }")
//!     .build()?;
//!
//! let html = "<!DOCTYPE html><html><body><h1>Welcome</h1></body></html>";
//! let inlined = inliner.inline(html)?;
//! assert!(inlined.contains("font-size: 24px"));
//! # Ok::<(), laravel_rust_mail_css_inliner_core::Error>(())
//! ```
#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod error;
mod inliner;
mod loader;
mod validate;

pub use error::Error;
pub use inliner::{
    CssInliner, CssInlinerBuilder, DEFAULT_MAX_ATTRIBUTES_PER_TAG, DEFAULT_MAX_CSS_BYTES,
    DEFAULT_MAX_CSS_DECLARATIONS, DEFAULT_MAX_CSS_RULES, DEFAULT_MAX_ELEMENTS, DEFAULT_MAX_HTML_BYTES,
    DEFAULT_MAX_LINK_TAGS, DEFAULT_MAX_NESTING_DEPTH, DEFAULT_MAX_OUTPUT_BYTES, InlinerOptions, LinkPolicy,
};
pub use loader::StylesheetLoader;

/// The version of this crate.
///
/// ```
/// assert!(!laravel_rust_mail_css_inliner_core::version().is_empty());
/// ```
#[must_use]
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_set() {
        assert_eq!(super::version(), env!("CARGO_PKG_VERSION"));
    }
}
