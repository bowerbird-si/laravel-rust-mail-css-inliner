# Cookbook

Complete recipes for inlining brand stylesheets into mailables, resolving local stylesheet links, handling external font links, rendering views, and using the core crate standalone.

## Recipe 1: Inline a brand stylesheet into every mailable

**Goal:** Load shared CSS files once at application startup and apply them to a custom `Mailable` while keeping plain-text bodies, attachments, headers, and tags intact.

**Setup:** Register `MailCssInlinerServiceProvider` and configure `MailCssInlinerConfig::css_file`.

```rust
use std::path::PathBuf;

use laravel::Application;
use laravel::mail::{self, Attachment, Mailable, Message};
use laravel_rust_mail_css_inliner::{
    MailCssInlinerConfig, MailCssInlinerServiceProvider, MailableExt,
};

struct InvoiceReady {
    invoice_id: u64,
    pdf_bytes: Vec<u8>,
}

impl Mailable for InvoiceReady {
    fn build(&self) -> laravel::Result<Message> {
        Ok(Message::new()
            .subject(format!("Invoice #{}", self.invoice_id))
            .header("X-Invoice-Id", self.invoice_id.to_string())
            .tag("category", "billing")
            .html(format!(
                "<!DOCTYPE html><html><head><style>.total {{ font-weight: bold; }}</style></head>\
                 <body><div class=\"card\"><p class=\"total\">Invoice #{}</p></div></body></html>",
                self.invoice_id
            ))
            .text(format!("Invoice #{} is attached.", self.invoice_id))
            .attach(Attachment::from_bytes(
                self.pdf_bytes.clone(),
                format!("invoice-{}.pdf", self.invoice_id),
            )))
    }
}

async fn send_invoice(brand_css: PathBuf, recipient: &str) -> laravel::Result<()> {
    let app = Application::configure()
        .with_envs([("APP_ENV", "testing")])
        .with_providers(|providers| {
            providers.add(MailCssInlinerServiceProvider::new());
        })
        .with_config(move |config, _env| {
            config
                .section_mut::<MailCssInlinerConfig>()
                .css_file(brand_css);
        })
        .try_create()?;
    app.boot().await?;

    app.scope(async || {
        mail::to(recipient)
            .send(
                InvoiceReady {
                    invoice_id: 1042,
                    pdf_bytes: b"%PDF-1.4".to_vec(),
                }
                .inlined(),
            )
            .await?;
        Ok(())
    })
    .await
}
```

**How it works and pitfalls:**
- Configured CSS files are read once when the service provider registers `MailCssInliner`, not on every email.
- `MailableExt::inlined()` works identically with `.send(...)`, `.queue(...)`, `.send_background(...)`, and `mail::render(...)`.
- If you add transport-specific options with `Message::with(...)` (such as Resend topics), call `inliner.inline_message(message)?` first and attach `.with(...)` to the returned `Message`, because `laravel::mail::Email` does not expose arbitrary transport options for reconstruction in `laravel-rust` 0.5.

## Recipe 2: Resolve local `<link rel="stylesheet">` tags from an allowlisted directory

**Goal:** Allow email templates to reference modular CSS files with `<link rel="stylesheet" href="...">` while blocking path traversal, escaping symlinks, and remote URLs.

**Setup:** Configure `allowed_link_dir` with the directory holding your email stylesheets.

```rust
use std::path::Path;

use laravel_rust_mail_css_inliner_core::{CssInliner, Error};

fn inline_template_with_links(styles_dir: &Path) -> Result<String, Error> {
    let inliner = CssInliner::builder()
        .allowed_link_dir(styles_dir)
        .build()?;

    let html = r#"<!DOCTYPE html>
<html>
<head>
  <link itemprop="target" href="https://example.test/orders/42">
  <link rel="stylesheet" href="base.css">
  <link rel="stylesheet" href="buttons.css">
</head>
<body>
  <a class="btn" href="https://example.test/orders/42">View order</a>
</body>
</html>"#;

    inliner.inline(html)
}
```

**How it works and pitfalls:**
- Stylesheet links are resolved in exact document order and stripped from the output HTML.
- Non-stylesheet `<link>` tags (such as schema.org `<link itemprop="target">`) stay in `<head>`.
- Any `href` using `..`, leading `/`, backslashes, symlinks pointing outside `styles_dir`, or `http://` / `https://` / `//` returns a typed `Error` (`DisallowedStylesheetPath` or `RemoteStylesheetDisabled`).

## Recipe 3: Keep external font `<link>` tags while inlining `<style>` and configured files

**Goal:** Inline your configured CSS files and `<style>` blocks while leaving external `<link rel="stylesheet" href="https://...">` font links untouched in `<head>` without making network requests.

```rust
use laravel_rust_mail_css_inliner_core::{CssInliner, Error, LinkPolicy};

fn inline_keeping_external_links() -> Result<String, Error> {
    let inliner = CssInliner::builder()
        .css("body { font-family: Inter, Arial, sans-serif; color: #111827; }")
        .link_policy(LinkPolicy::Ignore)
        .build()?;

    let html = r#"<!DOCTYPE html>
<html>
<head>
  <link rel="stylesheet" href="https://fonts.example.test/inter.css">
  <style>.heading { font-size: 20px; }</style>
</head>
<body>
  <h1 class="heading">Monthly digest</h1>
</body>
</html>"#;

    inliner.inline(html)
}
```

**How it works and pitfalls:**
- Under `LinkPolicy::Ignore`, `<link rel="stylesheet">` tags are never read from disk or fetched over the network, and they remain in the output HTML.
- Configured CSS files and `<style>` blocks are still inlined into matching elements.

## Recipe 4: Supply an in-memory `StylesheetLoader` for embedded templates

**Goal:** Resolve `<link rel="stylesheet">` tags from an in-memory map (for example, CSS files compiled into the binary with `include_str!`) without touching the filesystem.

```rust
use std::collections::BTreeMap;
use std::sync::Arc;

use laravel_rust_mail_css_inliner_core::{CssInliner, Error, StylesheetLoader};

struct EmbeddedStylesheets(BTreeMap<&'static str, &'static str>);

impl StylesheetLoader for EmbeddedStylesheets {
    fn load(&self, href: &str, max_bytes: usize) -> Result<String, Error> {
        let css = self
            .0
            .get(href)
            .ok_or_else(|| Error::loader(href, "embedded stylesheet not found"))?;
        if css.len() > max_bytes {
            return Err(Error::CssTooLarge {
                actual: css.len(),
                limit: max_bytes,
            });
        }
        Ok((*css).to_owned())
    }
}

fn inline_from_embedded_assets() -> Result<String, Error> {
    let mut assets = BTreeMap::new();
    assets.insert("mail/brand.css", ".badge { background-color: #ecfdf5; color: #065f46; }");

    let inliner = CssInliner::builder()
        .stylesheet_loader(Arc::new(EmbeddedStylesheets(assets)))
        .build()?;

    inliner.inline(
        r#"<!DOCTYPE html><html><head><link rel="stylesheet" href="mail/brand.css"></head><body><span class="badge">Paid</span></body></html>"#,
    )
}
```

**How it works and pitfalls:**
- `CssInliner` still enforces `max_link_tags` and cumulative `max_css_bytes` even when a custom `StylesheetLoader` is installed.
- If your custom loader performs network I/O, enforce your own host allowlist, scheme check, redirect limits, and timeouts inside `load`.
