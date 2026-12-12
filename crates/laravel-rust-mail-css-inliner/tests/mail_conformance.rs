//! Mail integration conformance tests replaying `conformance/fixtures/mail-messages.json`
//! through Laravel for Rust 0.3's `laravel::mail` subsystem.

#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use laravel::Application;
use laravel::mail::{self, Attachment, Message};
use laravel_rust_mail_css_inliner::{
    Inlined, MailCssInlinerConfig, MailCssInlinerServiceProvider, MailableExt, testing,
};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct FixtureFile {
    cases: Vec<FixtureCase>,
}

#[derive(Debug, Deserialize)]
struct FixtureCase {
    id: String,
    #[serde(rename = "in")]
    input: FixtureInput,
    out: FixtureOutput,
}

#[derive(Debug, Deserialize)]
struct FixtureInput {
    html: Option<String>,
    text: Option<String>,
    css_files: Vec<CssFileInput>,
    linked_files: BTreeMap<String, String>,
    attachments: Vec<AttachmentInput>,
}

#[derive(Debug, Deserialize)]
struct CssFileInput {
    path: String,
    content: String,
}

#[derive(Debug, Deserialize)]
struct AttachmentInput {
    filename: String,
    #[allow(dead_code)]
    content_type: String,
    body: String,
}

#[derive(Debug, Deserialize)]
struct FixtureOutput {
    text: Option<String>,
    attachments: Vec<AttachmentOutput>,
    dom: Option<DomSummary>,
    throws: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
struct AttachmentOutput {
    filename: String,
    body: String,
}

#[derive(Debug, Deserialize)]
struct DomSummary {
    styled_elements: Vec<StyledElement>,
}

#[derive(Debug, Deserialize)]
struct StyledElement {
    declarations: BTreeMap<String, String>,
}

fn load_mail_cases() -> Vec<FixtureCase> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance/fixtures/mail-messages.json");
    let raw = fs::read_to_string(&path).expect("read mail-messages.json");
    serde_json::from_str::<FixtureFile>(&raw)
        .expect("parse mail-messages.json")
        .cases
}

fn find_mail_case(id: &str) -> FixtureCase {
    load_mail_cases()
        .into_iter()
        .find(|c| c.id == id)
        .unwrap_or_else(|| panic!("case `{id}` not found"))
}

async fn boot_app(css_files: Vec<PathBuf>, link_dirs: Vec<PathBuf>) -> Application {
    let app = Application::configure()
        .with_envs([("APP_ENV", "testing"), ("MAIL_MAILER", "log")])
        .with_providers(|providers| {
            providers.add(MailCssInlinerServiceProvider::new());
        })
        .with_config(move |config, _env| {
            let section = config.section_mut::<MailCssInlinerConfig>();
            for file in css_files {
                section.css_file(file);
            }
            for dir in link_dirs {
                section.allowed_link_dir(dir);
            }
        })
        .try_create()
        .expect("create app");
    app.boot().await.expect("boot app");
    app
}

fn build_message_from_case(case: &FixtureCase) -> Message {
    let mut message = Message::new()
        .from("sender@example.test")
        .subject("Conformance Test");
    if let Some(html) = &case.input.html {
        message = message.html(html.clone());
    }
    if let Some(text) = &case.input.text {
        message = message.text(text.clone());
    }
    for att in &case.input.attachments {
        message = message.attach(Attachment::from_bytes(
            att.body.as_bytes().to_vec(),
            att.filename.clone(),
        ));
    }
    message
}

fn prepare_case_files(case: &FixtureCase) -> (tempfile::TempDir, Vec<PathBuf>, Vec<PathBuf>) {
    let temp = tempfile::tempdir().expect("tempdir");
    let mut css_files = Vec::new();
    for css_file in &case.input.css_files {
        let dest = temp.path().join("configured").join(&css_file.path);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).expect("mkdir");
        }
        fs::write(&dest, &css_file.content).expect("write css");
        css_files.push(dest);
    }

    let mut link_dirs = Vec::new();
    if !case.input.linked_files.is_empty() {
        let root = temp.path().join("linked");
        for (rel, content) in &case.input.linked_files {
            let dest = root.join(rel);
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent).expect("mkdir");
            }
            fs::write(&dest, content).expect("write linked css");
        }
        link_dirs.push(root);
    }
    (temp, css_files, link_dirs)
}

#[tokio::test]
async fn mail_html_body_matches_php_fixtures() {
    for id in [
        "mail:html-only",
        "mail:html-with-configured-css",
        "mail:html-with-link",
        "mail:laravel-message-sending",
    ] {
        let case = find_mail_case(id);
        let (_temp, css_files, link_dirs) = prepare_case_files(&case);
        let app = boot_app(css_files, link_dirs).await;

        app.scope(async || {
            let mail_fake = mail::fake();
            let inliner_fake = testing::fake().await.expect("install fake");

            mail::to("recipient@example.test")
                .send(build_message_from_case(&case).inlined())
                .await
                .expect("send inlined mail");

            inliner_fake.assert_inlined_times(1);
            let sent = mail_fake.sent::<Inlined<Message>>();
            assert_eq!(sent.len(), 1, "case `{id}`");

            let html = sent[0].html().expect("html body present");
            for el in &case.out.dom.as_ref().expect("dom").styled_elements {
                for (prop, val) in &el.declarations {
                    assert!(
                        html.contains(&format!("{prop}: {val}")),
                        "case `{id}` missing `{prop}: {val}` in:\n{html}"
                    );
                }
            }
            assert_eq!(
                sent[0].text(),
                case.out.text.as_deref(),
                "case `{id}` plain-text mismatch"
            );
        })
        .await;
    }
}

#[tokio::test]
async fn mail_plain_text_only_remains_unmodified() {
    for id in ["mail:plain-text-only", "mail:plain-text-with-attachment"] {
        let case = find_mail_case(id);
        let app = boot_app(Vec::new(), Vec::new()).await;

        app.scope(async || {
            let mail_fake = mail::fake();
            let inliner_fake = testing::fake().await.expect("install fake");

            mail::to("recipient@example.test")
                .send(build_message_from_case(&case).inlined())
                .await
                .expect("send plain text mail");

            inliner_fake.assert_nothing_inlined();
            let sent = mail_fake.sent::<Inlined<Message>>();
            assert_eq!(sent.len(), 1, "case `{id}`");
            assert!(sent[0].html().is_none(), "case `{id}` must stay text-only");
            assert_eq!(
                sent[0].text(),
                case.out.text.as_deref(),
                "case `{id}` text must remain byte-identical"
            );
            assert_eq!(
                sent[0].attachments().len(),
                case.out.attachments.len(),
                "case `{id}` attachment count mismatch"
            );
        })
        .await;
    }
}

#[tokio::test]
async fn mail_multipart_alternative_inlines_html_and_keeps_text() {
    for id in [
        "mail:multipart-alternative",
        "mail:multipart-alternative-with-attachment",
    ] {
        let case = find_mail_case(id);
        let app = boot_app(Vec::new(), Vec::new()).await;

        app.scope(async || {
            let mail_fake = mail::fake();
            mail::to("recipient@example.test")
                .send(build_message_from_case(&case).inlined())
                .await
                .expect("send multipart mail");

            let sent = mail_fake.sent::<Inlined<Message>>();
            assert_eq!(sent.len(), 1, "case `{id}`");
            let html = sent[0].html().expect("html body present");
            assert!(
                html.contains("color: #444444"),
                "case `{id}` expected inlined style in:\n{html}"
            );
            assert_eq!(
                sent[0].text(),
                case.out.text.as_deref(),
                "case `{id}` plain text must not be modified"
            );
            assert_eq!(
                sent[0].attachments().len(),
                case.out.attachments.len(),
                "case `{id}` attachment count mismatch"
            );
        })
        .await;
    }
}

#[tokio::test]
async fn mail_attachments_and_inline_images_are_preserved() {
    let case = find_mail_case("mail:html-with-attachment");
    let app = boot_app(Vec::new(), Vec::new()).await;

    app.scope(async || {
        let mail_fake = mail::fake();
        let message = build_message_from_case(&case)
            .embed("logo", Attachment::from_bytes(b"PNGDATA".to_vec(), "logo.png"));

        mail::to("recipient@example.test")
            .send(message.inlined())
            .await
            .expect("send with attachment and inline image");

        let sent = mail_fake.sent::<Inlined<Message>>();
        assert_eq!(sent.len(), 1);
        let html = sent[0].html().expect("html present");
        assert!(html.contains("color: #333333"));

        let attachments = sent[0].attachments();
        assert_eq!(attachments.len(), 2);
        assert_eq!(attachments[0].file_name(), case.out.attachments[0].filename);
        assert_eq!(attachments[1].file_name(), "logo.png");
        assert_eq!(attachments[1].content_id(), Some("logo"));

        // Verify MIME serialization keeps the attachment payload verbatim.
        let mime = sent[0].to_mime().await.expect("serialize mime");
        let mime_text = String::from_utf8_lossy(&mime);
        assert!(
            mime_text.contains(&case.out.attachments[0].body),
            "attachment payload missing from MIME output"
        );
    })
    .await;
}

#[tokio::test]
async fn mail_empty_body_passes_through_without_inlining() {
    let case = find_mail_case("mail:empty-body");
    assert!(case.out.throws.is_some());

    let app = boot_app(Vec::new(), Vec::new()).await;
    app.scope(async || {
        let mail_fake = mail::fake();
        let inliner_fake = testing::fake().await.expect("install fake");

        mail::to("recipient@example.test")
            .send(Message::new().subject("Empty Template").inlined())
            .await
            .expect("send empty-body message");

        inliner_fake.assert_nothing_inlined();
        let sent = mail_fake.sent::<Inlined<Message>>();
        assert_eq!(sent.len(), 1);
        assert!(sent[0].html().is_none());
        assert!(sent[0].text().is_none());
        assert_eq!(sent[0].subject(), "Empty Template");
    })
    .await;
}
