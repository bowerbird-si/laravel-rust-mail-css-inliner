//! Compiled and executed tests backing the recipes in `docs/cookbook.md` and `docs/testing.md`.

#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::fs;
use std::sync::Arc;

use laravel::Application;
use laravel::mail::{self, Attachment, Mailable, Message};
use laravel_rust_mail_css_inliner::{
    CssInliner, Error, Inlined, LinkPolicy, MailCssInlinerConfig, MailCssInlinerServiceProvider, MailableExt,
    StylesheetLoader, testing,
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

#[tokio::test]
async fn recipe_1_brand_stylesheet_mailable() {
    let dir = tempfile::tempdir().expect("tempdir");
    let brand_css = dir.path().join("brand.css");
    fs::write(&brand_css, ".card { border: 1px solid #e5e7eb; padding: 16px; }").expect("write brand.css");

    let app = Application::configure()
        .with_envs([("APP_ENV", "testing")])
        .with_providers(|providers| {
            providers.add(MailCssInlinerServiceProvider::new());
        })
        .with_config(move |config, _env| {
            config.section_mut::<MailCssInlinerConfig>().css_file(brand_css);
        })
        .try_create()
        .expect("create");
    app.boot().await.expect("boot");

    app.scope(async || {
        let mail_fake = mail::fake();
        let inliner_fake = testing::fake().await.expect("install fake");

        mail::to("billing@example.test")
            .send(
                InvoiceReady {
                    invoice_id: 1042,
                    pdf_bytes: b"%PDF-1.4".to_vec(),
                }
                .inlined(),
            )
            .await
            .expect("send invoice");

        inliner_fake
            .assert_inlined()
            .assert_inlined_times(1)
            .assert_inlined_where(|rec| rec.output_html.contains("padding: 16px"));

        let sent = mail_fake.sent::<Inlined<InvoiceReady>>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].mailable().inner().invoice_id, 1042);
        let html = sent[0].html().expect("html");
        assert!(html.contains("border: 1px solid #e5e7eb"));
        assert!(html.contains("font-weight: bold"));
        assert_eq!(sent[0].text(), Some("Invoice #1042 is attached."));
        assert_eq!(sent[0].attachments().len(), 1);
        assert_eq!(sent[0].attachments()[0].file_name(), "invoice-1042.pdf");
    })
    .await;
}

#[test]
fn recipe_2_allowlisted_local_links() {
    let dir = tempfile::tempdir().expect("tempdir");
    fs::write(
        dir.path().join("base.css"),
        ".btn { color: #ffffff; padding: 8px; }",
    )
    .expect("write base.css");
    fs::write(
        dir.path().join("buttons.css"),
        ".btn { background-color: #1d4ed8; }",
    )
    .expect("write buttons.css");

    let inliner = CssInliner::builder()
        .allowed_link_dir(dir.path())
        .build()
        .expect("build");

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

    let out = inliner.inline(html).expect("inline");
    assert!(out.contains("itemprop=\"target\""));
    assert!(!out.contains("base.css"));
    assert!(!out.contains("buttons.css"));
    assert!(out.contains("background-color: #1d4ed8"));
    assert!(out.contains("padding: 8px"));
}

#[test]
fn recipe_3_keep_external_font_links() {
    let inliner = CssInliner::builder()
        .css("body { font-family: Inter, Arial, sans-serif; color: #111827; }")
        .link_policy(LinkPolicy::Ignore)
        .build()
        .expect("build");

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

    let out = inliner.inline(html).expect("inline");
    assert!(out.contains("https://fonts.example.test/inter.css"));
    assert!(out.contains("font-size: 20px"));
    assert!(out.contains("color: #111827"));
}

#[test]
fn recipe_4_embedded_stylesheet_loader() {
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

    let mut assets = BTreeMap::new();
    assets.insert(
        "mail/brand.css",
        ".badge { background-color: #ecfdf5; color: #065f46; }",
    );

    let inliner = CssInliner::builder()
        .stylesheet_loader(Arc::new(EmbeddedStylesheets(assets)))
        .build()
        .expect("build");

    let out = inliner
        .inline(r#"<!DOCTYPE html><html><head><link rel="stylesheet" href="mail/brand.css"></head><body><span class="badge">Paid</span></body></html>"#)
        .expect("inline");
    assert!(out.contains("background-color: #ecfdf5"));
    assert!(out.contains("color: #065f46"));
    assert!(!out.contains("mail/brand.css"));
}
