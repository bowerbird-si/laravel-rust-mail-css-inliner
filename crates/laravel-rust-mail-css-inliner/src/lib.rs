//! Rust port of [`fedeisas/laravel-mail-css-inliner`](https://github.com/fedeisas/laravel-mail-css-inliner)
//! for [Laravel for Rust](https://github.com/laravel/rust-framework): inline CSS from `<style>`
//! blocks, configured CSS files, and opt-in allowlisted `<link rel="stylesheet">` tags into HTML
//! emails. Community package, not affiliated with Laravel.
//!
//! # Setup
//!
//! Register [`MailCssInlinerServiceProvider`] on your application and wrap outgoing mailables with
//! [`MailableExt::inlined`]:
//!
//! ```
//! use laravel::Application;
//! use laravel_rust_mail_css_inliner::MailCssInlinerServiceProvider;
//!
//! let _builder = Application::configure().with_providers(|providers| {
//!     providers.add(MailCssInlinerServiceProvider::new());
//! });
//! ```
//!
//! # Framework integration note
//!
//! `laravel-rust` 0.5 does not expose a pre-send mail event equivalent to PHP's
//! `Illuminate\Mail\Events\MessageSending`, so this adapter integrates via [`MailableExt::inlined`],
//! [`Inlined`], and [`MailCssInliner::inline_message`] / [`MailCssInliner::inline_view`] /
//! [`MailCssInliner::inline_html`].
//!
//! # Testing
//!
//! [`testing::fake`] records every HTML email passed through the application's [`MailCssInliner`]
//! inside `APP_ENV=testing` tests.
#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod testing;

mod config;
mod mailable;
mod provider;
mod service;

pub use config::{ConfigError, MailCssInlinerConfig};
pub use laravel_rust_mail_css_inliner_core::{
    CssInliner, CssInlinerBuilder, DEFAULT_MAX_ATTRIBUTES_PER_TAG, DEFAULT_MAX_CSS_BYTES,
    DEFAULT_MAX_CSS_DECLARATIONS, DEFAULT_MAX_CSS_RULES, DEFAULT_MAX_ELEMENTS, DEFAULT_MAX_HTML_BYTES,
    DEFAULT_MAX_LINK_TAGS, DEFAULT_MAX_NESTING_DEPTH, DEFAULT_MAX_OUTPUT_BYTES, Error, InlinerOptions,
    LinkPolicy, StylesheetLoader,
};
pub use mailable::{Inlined, MailableExt};
pub use provider::MailCssInlinerServiceProvider;
pub use service::MailCssInliner;

/// The version of this crate.
///
/// ```
/// assert!(!laravel_rust_mail_css_inliner::version().is_empty());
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
