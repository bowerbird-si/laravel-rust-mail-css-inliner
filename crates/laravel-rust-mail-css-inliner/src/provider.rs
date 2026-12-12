//! Service provider for `laravel-rust-mail-css-inliner`.
//!
//! PHP equivalent: `Fedeisas\LaravelMailCssInliner\LaravelMailCssInlinerServiceProvider`.

use laravel::config::{Config, Env};
use laravel::container::{Container, Registrar};
use laravel::foundation::ServiceProvider;

use crate::config::MailCssInlinerConfig;
use crate::service::{InlinerSlot, MailCssInliner};

/// Registers [`MailCssInlinerConfig`] and binds [`MailCssInliner`] as a singleton in the
/// application container.
///
/// PHP equivalent: `Fedeisas\LaravelMailCssInliner\LaravelMailCssInlinerServiceProvider`.
///
/// ```
/// use laravel::Application;
/// use laravel_rust_mail_css_inliner::MailCssInlinerServiceProvider;
///
/// let _builder = Application::configure().with_providers(|providers| {
///     providers.add(MailCssInlinerServiceProvider::new());
/// });
/// ```
#[derive(Debug, Clone, Copy, Default)]
#[non_exhaustive]
pub struct MailCssInlinerServiceProvider;

impl MailCssInlinerServiceProvider {
    /// Creates a new [`MailCssInlinerServiceProvider`].
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

impl ServiceProvider for MailCssInlinerServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
        config.set(InlinerSlot::new());
    }

    fn register(&self, app: &mut Registrar) {
        let config = app.config().section::<MailCssInlinerConfig>();
        let inliner = MailCssInliner::from_config_deferred(config);
        app.instance(inliner.clone());
        if let Some(slot) = app.config().get::<InlinerSlot>() {
            slot.bind(inliner);
        }
    }

    async fn boot(&self, app: &Container) -> laravel::Result<()> {
        app.config()
            .section::<MailCssInlinerConfig>()
            .validate()
            .map_err(|error| laravel::abort_with(500, error.to_string()))?;

        let inliner = app.resolve::<MailCssInliner>().await?;
        inliner.check()
    }
}
