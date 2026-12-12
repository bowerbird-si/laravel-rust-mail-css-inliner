//! Testing helpers for asserting CSS inlining behaviour in Laravel for Rust applications.
//!
//! Each application has its own [`MailCssInliner`] singleton, so a fake installed with [`fake`]
//! never leaks across tests. Installing a fake requires `APP_ENV=testing`.

use std::fmt;
use std::sync::{Arc, Mutex};

use laravel::config::app::Environment;
use laravel_rust_mail_css_inliner_core::{CssInliner, Error};

use crate::service::MailCssInliner;

/// A single HTML inlining call recorded by [`InlinerFake`].
///
/// [`fmt::Debug`] prints byte lengths rather than raw email bodies so diagnostic logs do not
/// accidentally expose email contents.
#[derive(Clone, PartialEq, Eq)]
pub struct InlinedRecord {
    /// HTML input passed to the inliner.
    pub input_html: String,
    /// HTML output returned by the inliner.
    pub output_html: String,
}

impl fmt::Debug for InlinedRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InlinedRecord")
            .field("input_html_bytes", &self.input_html.len())
            .field("output_html_bytes", &self.output_html.len())
            .finish()
    }
}

#[derive(Debug, Default)]
struct Record {
    active: bool,
    passthrough: bool,
    calls: Vec<InlinedRecord>,
}

/// Shared recording state inside [`MailCssInliner`].
#[derive(Debug, Clone, Default)]
pub(crate) struct FakeState {
    inner: Arc<Mutex<Record>>,
}

impl FakeState {
    pub(crate) fn is_active(&self) -> bool {
        self.inner.lock().map(|guard| guard.active).unwrap_or(false)
    }

    pub(crate) fn passthrough_mode(&self) -> Option<bool> {
        self.inner
            .lock()
            .ok()
            .and_then(|guard| guard.active.then_some(guard.passthrough))
    }

    pub(crate) fn activate(&self) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.active = true;
            guard.passthrough = false;
            guard.calls.clear();
        }
    }

    pub(crate) fn set_passthrough(&self, passthrough: bool) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.passthrough = passthrough;
        }
    }

    pub(crate) fn restore(&self) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.active = false;
            guard.passthrough = false;
            guard.calls.clear();
        }
    }

    pub(crate) fn record(&self, input_html: &str, output_html: &str) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.calls.push(InlinedRecord {
                input_html: input_html.to_owned(),
                output_html: output_html.to_owned(),
            });
        }
    }

    pub(crate) fn snapshot(&self) -> Vec<InlinedRecord> {
        self.inner
            .lock()
            .map(|guard| guard.calls.clone())
            .unwrap_or_default()
    }
}

/// Handle to the recording fake installed on the current application's [`MailCssInliner`].
///
/// By default, the fake still executes real CSS inlining while recording every input and output
/// HTML document. Call [`passthrough`](Self::passthrough) to skip CSS transformation while
/// continuing to record calls.
#[derive(Debug, Clone)]
pub struct InlinerFake {
    inliner: MailCssInliner,
}

impl InlinerFake {
    /// Switches the fake into passthrough mode: returns input HTML unchanged while recording every
    /// call.
    #[must_use]
    pub fn passthrough(self) -> Self {
        self.inliner.fake_state().set_passthrough(true);
        self
    }

    /// Returns all recorded inlining calls in order.
    #[must_use]
    pub fn recorded(&self) -> Vec<InlinedRecord> {
        self.inliner.fake_state().snapshot()
    }

    /// Asserts that at least one HTML document was inlined.
    ///
    /// # Panics
    ///
    /// Panics if no inlining calls were recorded.
    #[track_caller]
    pub fn assert_inlined(&self) -> &Self {
        let calls = self.recorded();
        assert!(
            !calls.is_empty(),
            "expected at least one HTML email to be inlined, but none were recorded"
        );
        self
    }

    /// Asserts that exactly `expected` HTML documents were inlined.
    ///
    /// # Panics
    ///
    /// Panics if the recorded count does not match `expected`.
    #[track_caller]
    pub fn assert_inlined_times(&self, expected: usize) -> &Self {
        let actual = self.recorded().len();
        assert_eq!(
            actual, expected,
            "expected {expected} HTML emails to be inlined, but recorded {actual}"
        );
        self
    }

    /// Asserts that no HTML document was passed to the inliner.
    ///
    /// # Panics
    ///
    /// Panics if any inlining call was recorded.
    #[track_caller]
    pub fn assert_nothing_inlined(&self) -> &Self {
        let actual = self.recorded().len();
        assert_eq!(
            actual, 0,
            "expected no HTML emails to be inlined, but recorded {actual}"
        );
        self
    }

    /// Asserts that at least one recorded inlining call satisfies `predicate`.
    ///
    /// # Panics
    ///
    /// Panics if no recorded call matches `predicate`.
    #[track_caller]
    pub fn assert_inlined_where(&self, predicate: impl Fn(&InlinedRecord) -> bool) -> &Self {
        let calls = self.recorded();
        assert!(
            calls.iter().any(predicate),
            "no recorded inlining call matched predicate (recorded {} call(s))",
            calls.len()
        );
        self
    }
}

/// Installs a recording fake on the current application's [`MailCssInliner`].
///
/// Refuses outside the testing environment (`APP_ENV=testing`).
///
/// # Errors
///
/// Returns an error if the application is not running in the `testing` environment or if
/// [`MailCssInliner`] is not registered in the container.
pub async fn fake() -> laravel::Result<InlinerFake> {
    if !matches!(laravel::config().app.env, Environment::Testing) {
        return Err(laravel::abort_with(
            500,
            "mail CSS inliner fake may only be installed when APP_ENV=testing",
        ));
    }
    let inliner = laravel::resolve::<MailCssInliner>().await?;
    let inliner = (*inliner).clone();
    inliner.fake_state().activate();
    Ok(InlinerFake { inliner })
}

/// Removes any active fake on the current application's [`MailCssInliner`].
///
/// # Errors
///
/// Returns an error if [`MailCssInliner`] is not registered in the container.
pub async fn restore() -> laravel::Result<()> {
    let inliner = laravel::resolve::<MailCssInliner>().await?;
    inliner.fake_state().restore();
    Ok(())
}

/// Creates a standalone [`MailCssInliner`] for unit tests with no configured CSS files.
#[must_use]
pub fn inliner() -> MailCssInliner {
    MailCssInliner::new()
}

/// Creates a standalone [`MailCssInliner`] pre-loaded with raw CSS text for unit tests.
///
/// # Errors
///
/// Returns [`Error`] if `css` exceeds the default CSS byte bound.
pub fn inliner_with_css(css: impl Into<String>) -> Result<MailCssInliner, Error> {
    let core = CssInliner::builder().css(css).build()?;
    Ok(MailCssInliner::from_inliner(core))
}
