# Migrating from PHP

Map every class, configuration key, and behaviour of `fedeisas/laravel-mail-css-inliner` 6.0.0 to `laravel-rust-mail-css-inliner` and review each deliberate difference.

## Concept and API mapping

| PHP (`fedeisas/laravel-mail-css-inliner` 6.0.0) | Rust (`laravel-rust-mail-css-inliner`) | Notes |
| --- | --- | --- |
| `LaravelMailCssInlinerServiceProvider` | `MailCssInlinerServiceProvider` | Registered via `Application::configure().with_providers(...)` |
| `config/css-inliner.php` (`css-inliner.css-files`) | `MailCssInlinerConfig::css_files` / `css_file(...)` | Configured via `MAIL_CSS_INLINER_CSS_FILES` or `with_config` |
| `php artisan vendor:publish` | `ApplicationBuilder::with_config` | Typed `Section` config replaces published PHP files |
| `new CssInlinerPlugin($files)` | `CssInliner::from_css_files(files)` / `CssInliner::builder()` | Framework-free core crate or adapter re-export |
| `new CssInlinerPlugin($files, $converter)` | `CssInliner::builder().options(...).stylesheet_loader(...)` | Custom options and optional `StylesheetLoader` |
| `Event::listen(MessageSending::class, ...)` | `mailable.inlined()` / `MailCssInliner::inline_message(...)` | Explicit wrapper while `laravel-rust` 0.5 has no pre-send mail event |
| `CssInlinerPlugin::handleSymfonyEvent(MessageEvent)` | Not applicable | `laravel-rust` uses `laravel::mail`, not Symfony Mailer |
| `<style>` blocks in HTML | Inlined and kept by default (`keep_style_tags = true`) | `@media` rules remain in `<style>` and are not inlined |
| `<link rel="stylesheet" href="...">` | Opt-in via `allowed_link_dirs` or `StylesheetLoader` | Exact lowercase `rel="stylesheet"` match; stripped after inlining |
| Non-stylesheet `<link>` tags | Preserved untouched | `<link itemprop="target">`, `<link rel="icon">`, etc. |

## Before and after

### Configuration

PHP (`config/css-inliner.php`):

```php
<?php

return [
    'css-files' => [
        public_path('css/mail.css'),
    ],
];
```

Rust (`src/app.rs` or `.env`):

```rust
use laravel::Application;
use laravel_rust_mail_css_inliner::{MailCssInlinerConfig, MailCssInlinerServiceProvider};

fn configure() -> laravel::foundation::ApplicationBuilder {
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

### Sending an email

PHP (automatic via `MessageSending` event listener):

```php
Mail::to($user)->send(new OrderShipped($order));
```

Rust (explicit `.inlined()` wrapper):

```rust
use laravel::mail::{self, Message};
use laravel_rust_mail_css_inliner::MailableExt;

async fn send(recipient: &str, message: Message) -> laravel::Result<()> {
    mail::to(recipient)
        .send(message.inlined())
        .await?;
    Ok(())
}
```

## Deliberate differences from PHP

Every `diverged` row in [`parity.toml`](../parity.toml) is listed here with what to do instead:

1. **Local `<link rel="stylesheet">` path restriction (`inliner.link_path_restriction`):**
   Local `<link>` paths are resolved only inside explicitly configured `allowed_link_dirs` (empty by default). Traversal (`..`), absolute paths, backslashes, NUL bytes, and symlinks leaving configured directories return `Error::DisallowedStylesheetPath`.
   *What to do:* configure `allowed_link_dir("resources/css/mail")` for local stylesheet links, or pass shared CSS through `css_file(...)`.

2. **Remote `<link rel="stylesheet">` fetching (`inliner.link_remote_stylesheet`):**
   Remote URLs (`http://`, `https://`, `//`, `file://`, `data:`, and other schemes) are disabled by default and return `Error::RemoteStylesheetDisabled`.
   *What to do:* pre-load static CSS files with `css_file(...)`, use `LinkPolicy::Ignore` to keep external font links untouched in `<head>`, or install a custom `StylesheetLoader` with your own URL allowlist and timeouts.

3. **`!important` vs existing inline styles (`inliner.important_vs_inline`):**
   Follows the W3C CSS cascade where stylesheet `!important` declarations override non-important inline `style="..."` attributes (while inline `!important` still beats stylesheet `!important`). PHP's `tijsverkoyen/css-to-inline-styles` keeps the existing inline style value.
   *What to do:* add `!important` to the inline declaration if it must override a stylesheet `!important` rule.

4. **Empty HTML input (`inliner.empty_html`):**
   Empty HTML (`""`) returns `Ok(String::new())` rather than throwing PHP 8's `DOMDocument::loadHTML(): ValueError`.

5. **HTML5 serialization (`inliner.html_serialization`):**
   Uses `html5ever` and `css-inline` HTML5 serialization rather than libxml2 HTML4 serialization. Modern `<!DOCTYPE html>`, attribute ordering, quote escaping, and declaration whitespace may differ while the inlined CSS declarations match.

6. **Custom converter (`inliner.custom_converter`):**
   PHP's `CssInlinerPlugin` accepts a replacement `TijsVerkoyen\CssToInlineStyles` instance. Rust exposes `InlinerOptions` and the `StylesheetLoader` trait on `CssInlinerBuilder` rather than swapping the underlying CSS engine.

7. **`data-css-inline="ignore"` (`inliner.ignore_attribute`):**
   PHP inlines every `<style>` block regardless of `data-css-inline` attributes. `css-inline` honors `data-css-inline="ignore"` to skip marked `<style>` blocks and elements.

8. **Empty-body emails (`mail.empty_body`):**
   PHP's Symfony Mailer `Email::getBody()` throws `LogicException` when an email has no text, HTML, or attachments. Laravel for Rust allows empty-body messages (such as provider template emails) and passes them through unchanged without invoking the inliner.

9. **UTF-8 mail bodies (`mail.charset_preserved`):**
   Laravel for Rust represents `Email::html()` and `Email::text()` as UTF-8 strings, so alternate MIME text-part charsets do not apply.

10. **Explicit provider registration (`laravel.provider_autodiscovery`):**
    PHP auto-discovers `LaravelMailCssInlinerServiceProvider` via Composer metadata. Laravel for Rust requires explicit registration with `providers.add(MailCssInlinerServiceProvider::new())`.

11. **Typed configuration (`laravel.config_publish`):**
    Configuration uses `MailCssInlinerConfig`, environment variables, and `with_config` instead of `vendor:publish`.

12. **Explicit mail wrapper (`laravel.event.message_sending`):**
    `laravel-rust` 0.5 has no `MessageSending` event or mutable `Email` hook, so wrap mailables with `.inlined()` or call `MailCssInliner::inline_message` / `inline_view` / `inline_html`.

13. **No Symfony Mailer events (`laravel.event.symfony_message`):**
    Laravel for Rust uses `laravel::mail` rather than Symfony Mailer.

## Migration traps

- **Transport options (`Message::with`) on HTML messages:** Plain-text-only and empty-body messages pass through `MailCssInliner::inline_message` and `Inlined<M>` unchanged, preserving any transport options attached via `Message::with(...)`. For HTML messages, `inline_message` rebuilds a `Message` from `laravel::mail::Email`, which does not expose arbitrary transport options in `laravel-rust` 0.5; attach `.with(...)` after calling `inline_message`, or inline HTML directly via `inline_html` / `inline_view` before building the `Message`.
- **Fake assertions:** When sending `OrderShipped.inlined()`, query `mail_fake.sent::<Inlined<OrderShipped>>()` rather than `mail_fake.sent::<OrderShipped>()`, and read your struct through `sent.mailable().inner()`.
- **CSS precedence:** As in PHP, `<style>` blocks apply first, then configured `css_files` in order, then `<link rel="stylesheet">` files in document order, then existing inline `style` attributes.
