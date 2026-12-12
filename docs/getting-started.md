# Getting started

Add `laravel-rust-mail-css-inliner` to a Laravel for Rust application, register its service provider, and send your first email with inlined CSS.

## Prerequisites

- Rust 1.99 or newer (edition 2024).
- A Laravel for Rust application on `laravel-rust` 0.3 (for the adapter crate).

## Install

Add the adapter crate to your `Cargo.toml`:

```toml
[dependencies]
laravel-rust-mail-css-inliner = { git = "https://github.com/bowerbird-si/laravel-rust-mail-css-inliner" }
```

If you do not need Laravel for Rust, depend on the framework-free core crate instead:

```toml
[dependencies]
laravel-rust-mail-css-inliner-core = { git = "https://github.com/bowerbird-si/laravel-rust-mail-css-inliner" }
```

## Inline an HTML email without a framework

`CssInliner` works on any HTML string. By default it keeps `<style>` blocks in the output so `@media` queries stay active in email clients that support them:

```rust
use laravel_rust_mail_css_inliner::{CssInliner, Error};

fn main() -> Result<(), Error> {
    let inliner = CssInliner::builder()
        .css(".cta { background-color: #1d4ed8; color: #ffffff; padding: 12px 20px; }")
        .build()?;

    let html = r#"<!DOCTYPE html>
<html>
<head>
  <style>
    h1 { font-size: 24px; color: #111111; }
    @media (max-width: 600px) { .cta { display: block; } }
  </style>
</head>
<body>
  <h1>Welcome</h1>
  <a class="cta" href="https://example.test/start">Get started</a>
</body>
</html>"#;

    let inlined = inliner.inline(html)?;
    println!("{inlined}");
    Ok(())
}
```

## Register the service provider

In your Laravel for Rust application setup, register `MailCssInlinerServiceProvider`:

```rust
use laravel::Application;
use laravel_rust_mail_css_inliner::{MailCssInlinerConfig, MailCssInlinerServiceProvider};

fn build_app() -> laravel::foundation::ApplicationBuilder {
    Application::configure()
        .with_providers(|providers| {
            providers.add(MailCssInlinerServiceProvider::new());
        })
        .with_config(|config, _env| {
            config
                .section_mut::<MailCssInlinerConfig>()
                .css_file("resources/css/mail.css");
        })
}
```

With no CSS files configured, the provider boots with empty `css_files` and still inlines every `<style>` block in your HTML emails.

## Send an inlined email

Laravel for Rust 0.3 does not expose a pre-send mail event, so wrap any `Mailable` or `Message` with `MailableExt::inlined()` before sending, queueing, or rendering:

```rust
use laravel::mail::{self, Message};
use laravel_rust_mail_css_inliner::MailableExt;

async fn send_welcome(recipient: &str) -> laravel::Result<()> {
    let message = Message::new()
        .subject("Welcome")
        .html("<!DOCTYPE html><html><head><style>h1 { color: #111111; }</style></head><body><h1>Hello</h1></body></html>")
        .text("Hello");

    mail::to(recipient)
        .send(message.inlined())
        .await?;
    Ok(())
}
```

Plain-text bodies, attachments, inline embedded images, recipients, headers, and tags stay intact. Plain-text-only and empty-body messages pass through without invoking the CSS inliner.

## Next

- Configure environment variables and bounds in [Configuration](configuration.md).
- See complete application patterns in the [Cookbook](cookbook.md).
- Test outgoing inlined mail in [Testing](testing.md).
- Review differences from the PHP package in [Migrating from PHP](migrating-from-php.md).
