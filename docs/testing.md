# Testing

Test outgoing inlined emails with `laravel::mail::fake()` and `laravel_rust_mail_css_inliner::testing::fake()`, or build standalone test inliners without booting an application.

## Asserting inlined emails with `mail::fake()` and `testing::fake()`

Install `laravel::mail::fake()` to capture outgoing emails and `testing::fake()` to record every HTML document passed through the application's `MailCssInliner`:

```rust
use laravel::Application;
use laravel::mail::{self, Message};
use laravel_rust_mail_css_inliner::{
    Inlined, MailCssInlinerServiceProvider, MailableExt, testing,
};

async fn assert_welcome_email_is_inlined(recipient: &str) -> laravel::Result<()> {
    let app = Application::configure()
        .with_envs([("APP_ENV", "testing")])
        .with_providers(|providers| {
            providers.add(MailCssInlinerServiceProvider::new());
        })
        .try_create()?;
    app.boot().await?;

    app.scope(async || {
        let mail_fake = mail::fake();
        let inliner_fake = testing::fake().await?;

        let message = Message::new()
            .subject("Welcome")
            .html("<!DOCTYPE html><html><head><style>h1 { color: #1e293b; }</style></head><body><h1>Hi</h1></body></html>")
            .text("Hi");

        mail::to(recipient)
            .send(message.inlined())
            .await?;

        inliner_fake
            .assert_inlined()
            .assert_inlined_times(1)
            .assert_inlined_where(|rec| rec.output_html.contains("color: #1e293b"));

        let sent = mail_fake.sent::<Inlined<Message>>();
        assert_eq!(sent.len(), 1);
        assert!(sent[0].html().is_some_and(|html| html.contains("color: #1e293b")));
        assert_eq!(sent[0].text(), Some("Hi"));
        Ok(())
    })
    .await
}
```

## Recording vs passthrough mode

By default, `testing::fake()` still runs the real CSS inliner so `mail::fake()` receives the actual inlined HTML while every input and output is recorded in `InlinerFake::recorded()`.

To skip CSS transformation while still recording calls, switch the fake to passthrough mode:

```rust
use laravel_rust_mail_css_inliner::testing;

async fn use_passthrough_fake() -> laravel::Result<()> {
    let fake = testing::fake().await?.passthrough();
    // Calls to MailCssInliner return the input HTML unchanged and are recorded.
    fake.assert_nothing_inlined();
    Ok(())
}
```

Call `testing::restore().await?` to remove the fake on the current application. Each `Application` instance holds its own `MailCssInliner` singleton, so fakes never leak between parallel tests.

## Environment guard

`testing::fake()` refuses to install outside `APP_ENV=testing` and returns a `500` error in `production`, `local`, or any other environment.

## Inspecting wrapped mailables

When you send a custom `Mailable` wrapped with `.inlined()`, `mail::fake()` records it under `Inlined<YourMailable>`. Call `sent.mailable().inner()` to assert on fields of your mailable struct:

```rust
use laravel::mail::{self, Mailable, Message};
use laravel_rust_mail_css_inliner::{Inlined, MailableExt};

struct ResetPassword {
    token_id: u64,
}

impl Mailable for ResetPassword {
    fn build(&self) -> laravel::Result<Message> {
        Ok(Message::new()
            .subject("Reset password")
            .html("<style>p { color: #333; }</style><p>Reset</p>"))
    }
}

async fn assert_mailable_fields(recipient: &str) -> laravel::Result<()> {
    let mail_fake = mail::fake();
    mail::to(recipient)
        .send(ResetPassword { token_id: 7 }.inlined())
        .await?;

    let sent = mail_fake.sent::<Inlined<ResetPassword>>();
    assert_eq!(sent[0].mailable().inner().token_id, 7);
    Ok(())
}
```

## Standalone helpers

For unit tests that do not boot a Laravel `Application`, build a `MailCssInliner` directly:

```rust
use laravel_rust_mail_css_inliner::testing;

fn test_helper_usage() -> Result<(), laravel_rust_mail_css_inliner::Error> {
    let inliner = testing::inliner_with_css("p { color: #0f766e; }")?;
    let out = inliner.inline_html("<html><body><p>Hello</p></body></html>")?;
    assert!(out.contains("color: #0f766e"));
    Ok(())
}
```
