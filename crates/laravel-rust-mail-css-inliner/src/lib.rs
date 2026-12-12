//! Rust port of fedeisas/laravel-mail-css-inliner: inline CSS from style blocks and stylesheets into HTML emails for Laravel for Rust.
//!
//! Upstream: <https://github.com/fedeisas/laravel-mail-css-inliner>
//!
//! ```
//! assert_eq!(laravel_rust_mail_css_inliner::version(), env!("CARGO_PKG_VERSION"));
//! ```
#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// The version of this crate.
///
/// ```
/// assert!(!laravel_rust_mail_css_inliner::version().is_empty());
/// ```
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
