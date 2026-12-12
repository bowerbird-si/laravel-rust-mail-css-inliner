//! Service provider, configuration, mailable wrapper, view helper, and testing fake tests.

#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::fs;

use laravel::Application;
use laravel::mail::{self, Mailable, Message};
use laravel::view::{Engine, Html, Template, view};
use laravel_rust_mail_css_inliner::{
    Inlined, LinkPolicy, MailCssInliner, MailCssInlinerConfig, MailCssInlinerServiceProvider, MailableExt,
    testing,
};

struct OrderShipped {
    order_id: u64,
}

impl Mailable for OrderShipped {
    fn build(&self) -> laravel::Result<Message> {
        Ok(Message::new()
            .subject(format!("Order #{} shipped", self.order_id))
            .reply_to("support@example.test")
            .header("X-Order-Id", self.order_id.to_string())
            .tag("kind", "shipping")
            .html(format!(
                "<!DOCTYPE html><html><head><style>.headline {{ color: #0f172a; }}</style></head><body><h1 class=\"headline\">Order #{}</h1><div class=\"brand\">Thanks</div></body></html>",
                self.order_id
            ))
            .text(format!("Order #{} shipped", self.order_id)))
    }
}

struct StaticHtmlEngine;

impl Engine for StaticHtmlEngine {
    fn render(&self, template: &Template<'_>) -> laravel::Result<Html> {
        Ok(Html::raw(template.source()?.into_owned()))
    }
}

#[tokio::test]
async fn service_provider_boots_with_default_empty_css_files() {
    let app = Application::configure()
        .with_envs([("APP_ENV", "testing")])
        .with_providers(|providers| {
            providers.add(MailCssInlinerServiceProvider::new());
        })
        .try_create()
        .expect("create");
    app.boot().await.expect("boot with defaults");

    app.scope(async || {
        let config = laravel::config();
        let section = config.section::<MailCssInlinerConfig>();
        assert!(section.all_css_files().is_empty());
        assert!(section.all_allowed_link_dirs().is_empty());
        assert!(section.keep_style_tags);
        assert!(!section.keep_link_tags);
        assert_eq!(section.link_policy, LinkPolicy::Reject);

        let inliner = laravel::resolve::<MailCssInliner>().await.expect("resolve");
        let out = inliner
            .inline_html("<html><head><style>p { color: #222; }</style></head><body><p>Ok</p></body></html>")
            .expect("inline");
        assert!(out.contains("color: #222"));
    })
    .await;
}

#[tokio::test]
async fn config_loads_css_files_from_env_and_code() {
    let dir = tempfile::tempdir().expect("tempdir");
    let env_css = dir.path().join("env.css");
    let code_css = dir.path().join("code.css");
    fs::write(&env_css, ".brand { padding: 12px; color: red; }").expect("write env css");
    fs::write(&code_css, ".brand { color: #16a34a; }").expect("write code css");

    let env_value = env_css.to_string_lossy().into_owned();
    let app = Application::configure()
        .with_envs([
            ("APP_ENV", "testing"),
            ("MAIL_CSS_INLINER_CSS_FILES", env_value.as_str()),
        ])
        .with_providers(|providers| {
            providers.add(MailCssInlinerServiceProvider::new());
        })
        .with_config(move |config, _env| {
            config.section_mut::<MailCssInlinerConfig>().css_file(code_css);
        })
        .try_create()
        .expect("create");
    app.boot().await.expect("boot");

    app.scope(async || {
        let mail_fake = mail::fake();

        mail::to("customer@example.test")
            .cc("audit@example.test")
            .send(OrderShipped { order_id: 42 }.inlined())
            .await
            .expect("send");

        let sent = mail_fake.sent::<Inlined<OrderShipped>>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].mailable().inner().order_id, 42);
        assert!(sent[0].has_to("customer@example.test"));
        assert!(sent[0].has_cc("audit@example.test"));
        assert_eq!(sent[0].subject(), "Order #42 shipped");
        assert_eq!(sent[0].reply_to().len(), 1);
        assert_eq!(sent[0].headers(), &[("X-Order-Id".to_owned(), "42".to_owned())]);
        assert_eq!(sent[0].tags(), &[("kind".to_owned(), "shipping".to_owned())]);
        assert_eq!(sent[0].text(), Some("Order #42 shipped"));

        let html = sent[0].html().expect("html");
        assert!(html.contains("color: #0f172a"), "style tag rule: {html}");
        assert!(html.contains("padding: 12px"), "env css rule: {html}");
        assert!(
            html.contains("color: #16a34a"),
            "code css overrides env css: {html}"
        );
    })
    .await;
}

#[tokio::test]
async fn boot_fails_when_configured_css_file_is_missing() {
    let app = Application::configure()
        .with_envs([("APP_ENV", "testing")])
        .with_providers(|providers| {
            providers.add(MailCssInlinerServiceProvider::new());
        })
        .with_config(|config, _env| {
            config
                .section_mut::<MailCssInlinerConfig>()
                .css_file("/nonexistent/path/does-not-exist.css");
        })
        .try_create()
        .expect("create");

    let err = app
        .boot()
        .await
        .expect_err("boot must fail on missing configured CSS file");
    assert!(
        err.to_string().contains("failed to read stylesheet"),
        "unexpected error: {err}"
    );
}

#[tokio::test]
async fn boot_fails_when_size_limits_are_zero() {
    let app = Application::configure()
        .with_envs([("APP_ENV", "testing")])
        .with_providers(|providers| {
            providers.add(MailCssInlinerServiceProvider::new());
        })
        .with_config(|config, _env| {
            config.section_mut::<MailCssInlinerConfig>().max_html_bytes = 0;
        })
        .try_create()
        .expect("create");

    let err = app.boot().await.expect_err("zero limit must fail boot");
    assert!(err.to_string().contains("MAIL_CSS_INLINER_MAX_HTML_BYTES"));
}

#[tokio::test]
async fn inline_view_renders_and_inlines_css() {
    let views_dir = tempfile::tempdir().expect("tempdir");
    fs::write(
        views_dir.path().join("welcome.tmpl"),
        "<!DOCTYPE html><html><head><style>.hero { color: #2563eb; }</style></head><body><h1 class=\"hero\">Hello</h1></body></html>",
    )
    .expect("write view");

    let views_root = views_dir.path().to_path_buf();
    let app = Application::configure()
        .with_envs([("APP_ENV", "testing")])
        .with_providers(|providers| {
            providers.add(MailCssInlinerServiceProvider::new());
        })
        .with_views(move |views, _config| {
            views.engine("tmpl", StaticHtmlEngine);
            views.namespace("emails", views_root);
        })
        .try_create()
        .expect("create");
    app.boot().await.expect("boot");

    app.scope(async || {
        let inliner = laravel::resolve::<MailCssInliner>().await.expect("resolve");
        let html = inliner
            .inline_view(view("emails::welcome", ()))
            .expect("inline_view");
        assert!(html.as_str().contains("color: #2563eb"));
    })
    .await;
}

#[tokio::test]
async fn queued_mail_is_inlined_before_queueing() {
    let app = Application::configure()
        .with_envs([("APP_ENV", "testing")])
        .with_providers(|providers| {
            providers.add(MailCssInlinerServiceProvider::new());
        })
        .try_create()
        .expect("create");
    app.boot().await.expect("boot");

    app.scope(async || {
        let mail_fake = mail::fake();

        mail::to("recipient@example.test")
            .queue(OrderShipped { order_id: 99 }.inlined())
            .await
            .expect("queue");

        let queued = mail_fake.queued::<Inlined<OrderShipped>>();
        assert_eq!(queued.len(), 1);
        assert_eq!(queued[0].mailable().inner().order_id, 99);
        assert!(queued[0].html().expect("html").contains("color: #0f172a"));
    })
    .await;
}

#[tokio::test]
async fn testing_fake_records_supports_passthrough_and_refuses_production() {
    let prod = Application::configure()
        .with_envs([("APP_ENV", "production")])
        .with_providers(|providers| {
            providers.add(MailCssInlinerServiceProvider::new());
        })
        .try_create()
        .expect("create prod");
    prod.boot().await.expect("boot prod");

    prod.scope(async || {
        let err = testing::fake().await.expect_err("fake must refuse production");
        assert!(err.to_string().contains("APP_ENV=testing"));
    })
    .await;

    let app = Application::configure()
        .with_envs([("APP_ENV", "testing")])
        .with_providers(|providers| {
            providers.add(MailCssInlinerServiceProvider::new());
        })
        .try_create()
        .expect("create test app");
    app.boot().await.expect("boot test app");

    app.scope(async || {
        let fake = testing::fake().await.expect("install fake");
        fake.assert_nothing_inlined();

        let inliner = laravel::resolve::<MailCssInliner>().await.expect("resolve");
        let raw = "<html><head><style>p { color: red; }</style></head><body><p>Hi</p></body></html>";
        let out = inliner.inline_html(raw).expect("inline");
        assert!(out.contains("color: red"));

        fake.assert_inlined()
            .assert_inlined_times(1)
            .assert_inlined_where(|rec| rec.output_html.contains("color: red"));

        let passthrough_fake = fake.passthrough();
        let unchanged = inliner.inline_html(raw).expect("passthrough");
        assert_eq!(unchanged, raw);
        passthrough_fake.assert_inlined_times(2);

        testing::restore().await.expect("restore");
        let after = inliner.inline_html(raw).expect("inline after restore");
        assert!(after.contains("color: red"));
        assert!(passthrough_fake.recorded().is_empty());
    })
    .await;
}

#[test]
fn standalone_testing_inliner_helpers_work_without_app() {
    let default_inliner = testing::inliner();
    let out = default_inliner
        .inline_html("<html><head><style>em { color: purple; }</style></head><body><em>Hi</em></body></html>")
        .expect("inline");
    assert!(out.contains("color: purple"));

    let styled = testing::inliner_with_css("p { color: teal; }").expect("with css");
    let out2 = styled
        .inline_html("<html><body><p>Note</p></body></html>")
        .expect("inline");
    assert!(out2.contains("color: teal"));
}
