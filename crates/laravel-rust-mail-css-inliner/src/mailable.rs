//! Mailable wrapper for inlining CSS on outgoing Laravel for Rust emails.

use laravel::http::{IntoResponse, Response};
use laravel::mail::{self, Mailable, Message};

use crate::service::MailCssInliner;

/// A [`Mailable`] wrapper that inlines CSS into the wrapped mailable's HTML body before delivery.
///
/// Works with `mail::to(...).send(...)`, `.queue(...)`, `.send_background(...)`, `mail::render(...)`,
/// `mail::fake()`, and HTTP mail previews (`IntoResponse`). Plain-text bodies, attachments, inline
/// images, recipients, subject, headers, and tags are preserved unmodified.
///
/// Because `laravel-rust` 0.3 does not expose a pre-send mail event equivalent to PHP's
/// `Illuminate\Mail\Events\MessageSending`, wrapping a mailable with [`MailableExt::inlined`] is
/// the primary way to inline CSS on outgoing mail.
///
/// ```no_run
/// use laravel::mail::{self, Message};
/// use laravel_rust_mail_css_inliner::MailableExt;
///
/// # async fn example() -> laravel::Result<()> {
/// let message = Message::new()
///     .subject("Welcome")
///     .html("<html><head><style>h1 { color: #111; }</style></head><body><h1>Hi</h1></body></html>")
///     .text("Hi");
///
/// mail::to("recipient@example.test")
///     .send(message.inlined())
///     .await?;
/// # Ok(()) }
/// ```
#[derive(Debug, Clone)]
pub struct Inlined<M> {
    inner: M,
    inliner: Option<MailCssInliner>,
}

impl<M> Inlined<M> {
    /// Wraps `mailable` to inline its HTML body using the application's registered
    /// [`MailCssInliner`] (or default options when no provider is registered).
    #[must_use]
    pub fn new(mailable: M) -> Self {
        Self {
            inner: mailable,
            inliner: None,
        }
    }

    /// Wraps `mailable` to inline its HTML body using an explicit [`MailCssInliner`].
    #[must_use]
    pub fn with_inliner(mailable: M, inliner: MailCssInliner) -> Self {
        Self {
            inner: mailable,
            inliner: Some(inliner),
        }
    }

    /// Returns a reference to the wrapped mailable, useful in `mail::fake()` assertions.
    #[must_use]
    pub fn inner(&self) -> &M {
        &self.inner
    }

    /// Unwraps and returns the inner mailable.
    #[must_use]
    pub fn into_inner(self) -> M {
        self.inner
    }
}

impl<M: Mailable> Mailable for Inlined<M> {
    fn build(&self) -> laravel::Result<Message> {
        let message = self.inner.build()?;
        let inliner = match &self.inliner {
            Some(inliner) => inliner.clone(),
            None => MailCssInliner::current(),
        };
        inliner.inline_message(message)
    }
}

impl<M: Mailable> IntoResponse for Inlined<M> {
    fn into_response(self) -> Response {
        match mail::render(self) {
            Ok(email) => email.into_response(),
            Err(error) => error.into_response(),
        }
    }
}

/// Extension methods for wrapping any [`Mailable`] with CSS inlining.
pub trait MailableExt: Mailable + Sized {
    /// Wraps this mailable so its HTML body is inlined using the application's configured
    /// [`MailCssInliner`].
    #[must_use]
    fn inlined(self) -> Inlined<Self> {
        Inlined::new(self)
    }

    /// Wraps this mailable so its HTML body is inlined using a specific [`MailCssInliner`].
    #[must_use]
    fn inlined_with(self, inliner: MailCssInliner) -> Inlined<Self> {
        Inlined::with_inliner(self, inliner)
    }
}

impl<M: Mailable> MailableExt for M {}
