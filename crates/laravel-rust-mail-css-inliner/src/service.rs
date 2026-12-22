//! Application mail CSS inliner service.
//!
//! PHP equivalent: `Fedeisas\LaravelMailCssInliner\CssInlinerPlugin` bound as a singleton.

use std::fmt;
use std::sync::{Arc, OnceLock};

use laravel::mail::{self, Email, Mailable, Message};
use laravel::view::{Html, View};
use laravel_rust_mail_css_inliner_core::{CssInliner, Error};

use crate::config::MailCssInlinerConfig;
use crate::mailable::Inlined;
use crate::testing::FakeState;

/// Per-application synchronous slot stored in `laravel::config::Config` so synchronous
/// `Mailable::build` calls (`mailable.inlined()`) resolve the application's registered
/// [`MailCssInliner`] without global state.
#[derive(Debug, Clone, Default)]
pub(crate) struct InlinerSlot {
    cell: Arc<OnceLock<MailCssInliner>>,
}

impl InlinerSlot {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn bind(&self, inliner: MailCssInliner) {
        let _ = self.cell.set(inliner);
    }

    pub(crate) fn get(&self) -> Option<MailCssInliner> {
        self.cell.get().cloned()
    }
}

struct Inner {
    core: Result<CssInliner, String>,
    fake: FakeState,
}

/// Application service that inlines CSS into HTML emails, views, and mailables.
///
/// Registered as a singleton by [`MailCssInlinerServiceProvider`](crate::MailCssInlinerServiceProvider).
/// PHP equivalent: `Fedeisas\LaravelMailCssInliner\CssInlinerPlugin`.
#[derive(Clone)]
pub struct MailCssInliner {
    inner: Arc<Inner>,
}

impl fmt::Debug for MailCssInliner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MailCssInliner")
            .field("configured", &self.inner.core.is_ok())
            .field("fake_active", &self.inner.fake.is_active())
            .finish()
    }
}

impl Default for MailCssInliner {
    fn default() -> Self {
        Self::new()
    }
}

impl MailCssInliner {
    /// Creates a default inliner with no configured CSS files and default security bounds.
    #[must_use]
    pub fn new() -> Self {
        Self::from_inliner(CssInliner::new())
    }

    /// Wraps an already-constructed core [`CssInliner`].
    #[must_use]
    pub fn from_inliner(inliner: CssInliner) -> Self {
        Self {
            inner: Arc::new(Inner {
                core: Ok(inliner),
                fake: FakeState::default(),
            }),
        }
    }

    /// Builds a [`MailCssInliner`] from [`MailCssInlinerConfig`].
    ///
    /// # Errors
    ///
    /// Fails if any configured CSS file or allowed link directory cannot be read or validated.
    pub fn from_config(config: &MailCssInlinerConfig) -> Result<Self, Error> {
        let core = config.build_inliner()?;
        Ok(Self::from_inliner(core))
    }

    /// Builds a [`MailCssInliner`] during `ServiceProvider::register`, retaining any configuration
    /// build failure so `ServiceProvider::boot` can report it cleanly.
    pub(crate) fn from_config_deferred(config: &MailCssInlinerConfig) -> Self {
        let core = config.build_inliner().map_err(|err| err.to_string());
        Self {
            inner: Arc::new(Inner {
                core,
                fake: FakeState::default(),
            }),
        }
    }

    /// Returns the active application's registered [`MailCssInliner`], or a default inliner if
    /// [`MailCssInlinerServiceProvider`](crate::MailCssInlinerServiceProvider) was not registered.
    ///
    /// # Panics
    ///
    /// Panics if called outside a Laravel application context.
    #[must_use]
    pub fn current() -> Self {
        laravel::config()
            .get::<InlinerSlot>()
            .and_then(InlinerSlot::get)
            .unwrap_or_else(Self::new)
    }

    /// Verifies that the service's underlying [`CssInliner`] initialized without error.
    pub(crate) fn check(&self) -> laravel::Result<()> {
        match &self.inner.core {
            Ok(_) => Ok(()),
            Err(message) => Err(laravel::abort_with(500, message.clone())),
        }
    }

    pub(crate) fn fake_state(&self) -> &FakeState {
        &self.inner.fake
    }

    fn core(&self) -> Result<&CssInliner, Error> {
        self.inner
            .core
            .as_ref()
            .map_err(|message| Error::InvalidConfigPath {
                message: message.clone(),
            })
    }

    /// Inlines CSS into an HTML string using the service's configured stylesheets and options.
    ///
    /// # Errors
    ///
    /// Returns [`Error`] if configuration initialization failed, input bounds are exceeded, a
    /// stylesheet link is rejected, or inlining fails.
    pub fn inline_html(&self, html: &str) -> Result<String, Error> {
        self.inline_html_with_css(html, "")
    }

    /// Inlines CSS into an HTML string with additional caller-supplied CSS appended after
    /// configured files and `<link>` stylesheets.
    ///
    /// # Errors
    ///
    /// Same as [`inline_html`](Self::inline_html).
    pub fn inline_html_with_css(&self, html: &str, extra_css: &str) -> Result<String, Error> {
        if let Some(passthrough) = self.inner.fake.passthrough_mode() {
            if passthrough {
                let output = html.to_owned();
                self.inner.fake.record(html, &output);
                return Ok(output);
            }
            let output = self.core()?.inline_with_css(html, extra_css)?;
            self.inner.fake.record(html, &output);
            return Ok(output);
        }

        self.core()?.inline_with_css(html, extra_css)
    }

    /// Renders a Laravel [`View`] and inlines CSS into its HTML output.
    ///
    /// # Errors
    ///
    /// Fails if the view cannot be rendered or CSS inlining fails.
    ///
    /// # Panics
    ///
    /// Panics if called outside a Laravel application context.
    pub fn inline_view(&self, view: View) -> laravel::Result<Html> {
        let rendered = view.render()?;
        let inlined = self
            .inline_html(rendered.as_str())
            .map_err(|err| laravel::abort_with(500, err.to_string()))?;
        Ok(Html::raw(inlined))
    }

    /// Wraps a [`Mailable`] so its HTML body is inlined when built for sending, queueing, or
    /// rendering.
    ///
    /// PHP equivalent: automatic inlining via `CssInlinerPlugin` on `MessageSending`.
    #[must_use]
    pub fn inline_mailable<M: Mailable>(&self, mailable: M) -> Inlined<M> {
        Inlined::with_inliner(mailable, self.clone())
    }

    /// Renders a [`Message`], inlines CSS into its HTML body (if any), and returns a rebuilt
    /// [`Message`] with plain-text bodies, attachments, inline images, recipients, subject,
    /// headers, and tags preserved.
    ///
    /// Plain-text-only and empty-body messages are returned unchanged without invoking the CSS
    /// inliner (preserving any transport options added with [`Message::with`]).
    ///
    /// For messages with an HTML body, transport-specific options added with [`Message::with`]
    /// (such as Resend topics) cannot be read back from [`Email`] in `laravel-rust` 0.5; either
    /// apply `.with(...)` on the returned `Message` or inline HTML directly with
    /// [`inline_html`](Self::inline_html) / [`inline_view`](Self::inline_view) before building the
    /// `Message`.
    ///
    /// # Errors
    ///
    /// Fails if rendering `message` fails or CSS inlining fails.
    ///
    /// # Panics
    ///
    /// Panics if called outside a Laravel application context.
    pub fn inline_message(&self, message: Message) -> laravel::Result<Message> {
        let email = mail::render(message.clone())?;
        if email.html().is_none() {
            return Ok(message);
        }
        self.rebuild_message_from_email(&email)
    }

    pub(crate) fn rebuild_message_from_email(&self, email: &Email) -> laravel::Result<Message> {
        let mut rebuilt = Message::new().from(email.from().clone()).subject(email.subject());

        if !email.reply_to().is_empty() {
            rebuilt = rebuilt.reply_to(email.reply_to().to_vec());
        }
        if !email.to().is_empty() {
            rebuilt = rebuilt.to(email.to().to_vec());
        }
        if !email.cc().is_empty() {
            rebuilt = rebuilt.cc(email.cc().to_vec());
        }
        if !email.bcc().is_empty() {
            rebuilt = rebuilt.bcc(email.bcc().to_vec());
        }

        if let Some(html) = email.html() {
            let inlined = self
                .inline_html(html)
                .map_err(|err| laravel::abort_with(500, err.to_string()))?;
            rebuilt = rebuilt.html(inlined);
        }

        if let Some(text) = email.text() {
            rebuilt = rebuilt.text(text.to_owned());
        }

        for attachment in email.attachments() {
            rebuilt = rebuilt.attach(attachment.clone());
        }

        for (name, value) in email.headers() {
            rebuilt = rebuilt.header(name.clone(), value.clone());
        }

        for (name, value) in email.tags() {
            rebuilt = rebuilt.tag(name.clone(), value.clone());
        }

        Ok(rebuilt)
    }
}
