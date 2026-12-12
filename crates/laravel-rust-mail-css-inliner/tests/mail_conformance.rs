//! Mail integration conformance tests replaying `conformance/fixtures/mail-messages.json`
//! through Laravel for Rust 0.3's `laravel::mail` subsystem.

#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use html5ever::tendril::StrTendril;
use html5ever::tokenizer::states::RawKind;
use html5ever::tokenizer::{
    BufferQueue, Tag, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts,
};
use laravel::Application;
use laravel::mail::{self, Attachment, Message, resend};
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

#[derive(Debug, Deserialize, PartialEq, Eq)]
struct DomSummary {
    styled_elements: Vec<StyledElement>,
    style_tag_count: usize,
    remaining_links: Vec<BTreeMap<String, String>>,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
struct StyledElement {
    tag: String,
    id: Option<String>,
    class: Option<String>,
    declarations: BTreeMap<String, String>,
}

fn inspect_html_dom(html: &str) -> DomSummary {
    struct Inspector {
        styled_elements: RefCell<Vec<StyledElement>>,
        style_tag_count: RefCell<usize>,
        remaining_links: RefCell<Vec<BTreeMap<String, String>>>,
    }

    impl TokenSink for Inspector {
        type Handle = ();

        fn process_token(&self, token: Token, _line_number: u64) -> TokenSinkResult<Self::Handle> {
            let Token::TagToken(Tag {
                kind: TagKind::StartTag,
                name,
                attrs,
                ..
            }) = token
            else {
                return TokenSinkResult::Continue;
            };

            let tag = name.to_string().to_ascii_lowercase();
            let mut id: Option<String> = None;
            let mut class: Option<String> = None;
            let mut style: Option<String> = None;
            let mut link_attrs = BTreeMap::new();

            for attr in attrs {
                let attr_name = attr.name.local.to_string().to_ascii_lowercase();
                let value = attr.value.to_string();
                match attr_name.as_str() {
                    "id" if id.is_none() => id = Some(value.clone()),
                    "class" if class.is_none() => class = Some(value.clone()),
                    "style" if style.is_none() => style = Some(value.clone()),
                    _ => {}
                }
                if tag == "link" && matches!(attr_name.as_str(), "rel" | "type" | "href" | "itemprop") {
                    link_attrs.entry(attr_name).or_insert(value);
                }
            }

            if tag == "style" {
                *self.style_tag_count.borrow_mut() += 1;
                return TokenSinkResult::RawData(RawKind::Rawtext);
            }
            if tag == "script" {
                return TokenSinkResult::RawData(RawKind::ScriptData);
            }
            if matches!(tag.as_str(), "xmp" | "iframe" | "noembed" | "noframes") {
                return TokenSinkResult::RawData(RawKind::Rawtext);
            }
            if matches!(tag.as_str(), "textarea" | "title") {
                return TokenSinkResult::RawData(RawKind::Rcdata);
            }
            if tag == "link" {
                self.remaining_links.borrow_mut().push(link_attrs);
            }
            if let Some(raw_style) = style {
                let mut decls = BTreeMap::new();
                for part in raw_style.split(';') {
                    let trimmed = part.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    if let Some((prop, val)) = trimmed.split_once(':') {
                        decls.insert(
                            prop.trim().to_ascii_lowercase(),
                            val.split_whitespace().collect::<Vec<_>>().join(" "),
                        );
                    }
                }
                self.styled_elements.borrow_mut().push(StyledElement {
                    tag,
                    id,
                    class,
                    declarations: decls,
                });
            }

            TokenSinkResult::Continue
        }
    }

    let sink = Inspector {
        styled_elements: RefCell::new(Vec::new()),
        style_tag_count: RefCell::new(0),
        remaining_links: RefCell::new(Vec::new()),
    };
    let tokenizer = Tokenizer::new(sink, TokenizerOpts::default());
    let buffer = BufferQueue::default();
    buffer.push_back(StrTendril::from_slice(html));
    let _ = tokenizer.feed(&buffer);
    tokenizer.end();

    DomSummary {
        styled_elements: tokenizer.sink.styled_elements.into_inner(),
        style_tag_count: *tokenizer.sink.style_tag_count.borrow(),
        remaining_links: tokenizer.sink.remaining_links.into_inner(),
    }
}

fn assert_html_dom_matches(id: &str, actual_html: &str, expected: &DomSummary) {
    let actual = inspect_html_dom(actual_html);
    assert_eq!(
        actual, *expected,
        "case `{id}` DOM style/link mismatch\nactual html:\n{actual_html}"
    );
}

/// Structured RFC 2046 MIME part tree for asserting exact multipart nesting, content types,
/// content IDs, and part payloads.
#[derive(Debug)]
struct MimeNode {
    media_type: String,
    content_id: Option<String>,
    body: String,
    parts: Vec<MimeNode>,
}

fn parse_mime_tree(raw: &str) -> MimeNode {
    let normalized = raw.replace("\r\n", "\n");
    let (header_block, body) = normalized.split_once("\n\n").unwrap_or((normalized.as_str(), ""));

    // Unfold RFC 5322 folded headers.
    let mut headers: Vec<(String, String)> = Vec::new();
    for line in header_block.lines() {
        if (line.starts_with(' ') || line.starts_with('\t')) && !headers.is_empty() {
            if let Some(last) = headers.last_mut() {
                last.1.push(' ');
                last.1.push_str(line.trim());
            }
        } else if let Some((name, value)) = line.split_once(':') {
            headers.push((name.trim().to_ascii_lowercase(), value.trim().to_owned()));
        }
    }

    let content_type_raw = headers
        .iter()
        .find(|(k, _)| k == "content-type")
        .map(|(_, v)| v.as_str())
        .unwrap_or("text/plain");
    let media_type = content_type_raw
        .split(';')
        .next()
        .unwrap_or("text/plain")
        .trim()
        .to_ascii_lowercase();
    let content_id = headers
        .iter()
        .find(|(k, _)| k == "content-id")
        .map(|(_, v)| v.trim().to_owned());

    let mut parts = Vec::new();
    if media_type.starts_with("multipart/")
        && let Some(boundary) = extract_mime_boundary(content_type_raw)
    {
        let delimiter = format!("--{boundary}");
        let end_delimiter = format!("--{boundary}--");
        let mut current: Option<String> = None;
        for line in body.lines() {
            if line == end_delimiter {
                if let Some(part_raw) = current.take() {
                    parts.push(parse_mime_tree(part_raw.trim_start_matches('\n')));
                }
                break;
            }
            if line == delimiter {
                if let Some(part_raw) = current.take() {
                    parts.push(parse_mime_tree(part_raw.trim_start_matches('\n')));
                }
                current = Some(String::new());
                continue;
            }
            if let Some(buf) = current.as_mut() {
                buf.push_str(line);
                buf.push('\n');
            }
        }
    }

    MimeNode {
        media_type,
        content_id,
        body: body.trim().to_owned(),
        parts,
    }
}

fn extract_mime_boundary(content_type: &str) -> Option<String> {
    for param in content_type.split(';').skip(1) {
        let trimmed = param.trim();
        if let Some((k, v)) = trimmed.split_once('=')
            && k.trim().eq_ignore_ascii_case("boundary")
        {
            return Some(v.trim().trim_matches('"').to_owned());
        }
    }
    None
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
        message = message.attach(
            Attachment::from_bytes(att.body.as_bytes().to_vec(), att.filename.clone())
                .content_type(att.content_type.clone()),
        );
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
            assert_html_dom_matches(id, html, case.out.dom.as_ref().expect("expected dom"));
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

            let message = build_message_from_case(&case).with(resend::Topic::new("updates"));

            mail::to("recipient@example.test")
                .send(message.inlined())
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
            // Plain-text-only messages pass through unchanged, preserving transport options.
            let topic: Option<resend::Topic> = sent[0].option().expect("read topic");
            assert!(topic.is_some(), "case `{id}` must preserve Resend topic");
            assert_eq!(
                sent[0].attachments().len(),
                case.out.attachments.len(),
                "case `{id}` attachment count mismatch"
            );
            if !case.out.attachments.is_empty() {
                assert_eq!(
                    sent[0].attachments()[0].mime_type(),
                    case.input.attachments[0].content_type
                );
                let mime = sent[0].to_mime().await.expect("serialize mime");
                let tree = parse_mime_tree(&String::from_utf8_lossy(&mime));
                assert_eq!(tree.media_type, "multipart/mixed");
                assert_eq!(tree.parts.len(), 2);
                assert_eq!(tree.parts[0].media_type, "text/plain");
                assert_eq!(tree.parts[1].media_type, case.input.attachments[0].content_type);
                assert!(tree.parts[1].body.contains(&case.out.attachments[0].body));
            }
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
            // Assert inlined style attributes on the target DOM elements, not just raw substrings.
            assert_html_dom_matches(id, html, case.out.dom.as_ref().expect("expected dom"));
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

            let mime = sent[0].to_mime().await.expect("serialize mime");
            let tree = parse_mime_tree(&String::from_utf8_lossy(&mime));
            if case.out.attachments.is_empty() {
                assert_eq!(tree.media_type, "multipart/alternative", "case `{id}` root");
                assert_eq!(tree.parts.len(), 2, "case `{id}` alternative child count");
                let child_types: Vec<&str> = tree.parts.iter().map(|p| p.media_type.as_str()).collect();
                assert!(
                    child_types.contains(&"text/plain"),
                    "case `{id}`: {child_types:?}"
                );
                assert!(child_types.contains(&"text/html"), "case `{id}`: {child_types:?}");
            } else {
                assert_eq!(
                    sent[0].attachments()[0].file_name(),
                    case.out.attachments[0].filename
                );
                assert_eq!(
                    sent[0].attachments()[0].mime_type(),
                    case.input.attachments[0].content_type
                );
                assert_eq!(tree.media_type, "multipart/mixed", "case `{id}` root");
                assert_eq!(tree.parts.len(), 2, "case `{id}` mixed child count");
                assert_eq!(
                    tree.parts[0].media_type, "multipart/alternative",
                    "case `{id}` first child must be multipart/alternative"
                );
                let alt_types: Vec<&str> = tree.parts[0]
                    .parts
                    .iter()
                    .map(|p| p.media_type.as_str())
                    .collect();
                assert!(alt_types.contains(&"text/plain"), "case `{id}`: {alt_types:?}");
                assert!(alt_types.contains(&"text/html"), "case `{id}`: {alt_types:?}");
                assert_eq!(
                    tree.parts[1].media_type, case.input.attachments[0].content_type,
                    "case `{id}` attachment part media type"
                );
                assert!(
                    tree.parts[1].body.contains(&case.out.attachments[0].body),
                    "case `{id}` attachment payload missing from MIME attachment part"
                );
            }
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
        let message = build_message_from_case(&case).embed(
            "logo",
            Attachment::from_bytes(b"PNGDATA".to_vec(), "logo.png").content_type("image/png"),
        );

        mail::to("recipient@example.test")
            .send(message.inlined())
            .await
            .expect("send with attachment and inline image");

        let sent = mail_fake.sent::<Inlined<Message>>();
        assert_eq!(sent.len(), 1);
        let html = sent[0].html().expect("html present");
        assert_html_dom_matches(
            "mail:html-with-attachment",
            html,
            case.out.dom.as_ref().expect("expected dom"),
        );

        let attachments = sent[0].attachments();
        assert_eq!(attachments.len(), 2);
        assert_eq!(attachments[0].file_name(), case.out.attachments[0].filename);
        assert_eq!(attachments[0].mime_type(), case.input.attachments[0].content_type);
        assert_eq!(attachments[1].file_name(), "logo.png");
        assert_eq!(attachments[1].mime_type(), "image/png");
        assert_eq!(attachments[1].content_id(), Some("logo"));

        // Parse the MIME tree and verify exact nesting, Content-Type, Content-ID, and payloads
        // on their respective parts.
        let mime = sent[0].to_mime().await.expect("serialize mime");
        let tree = parse_mime_tree(&String::from_utf8_lossy(&mime));
        assert_eq!(tree.media_type, "multipart/mixed");
        assert_eq!(tree.parts.len(), 2);

        let related = &tree.parts[0];
        assert_eq!(related.media_type, "multipart/related");
        assert_eq!(related.parts.len(), 2);
        assert_eq!(related.parts[0].media_type, "text/html");

        let inline_img = &related.parts[1];
        assert_eq!(inline_img.media_type, "image/png");
        assert_eq!(inline_img.content_id.as_deref(), Some("<logo>"));
        // Base64("PNGDATA") == "UE5HREFUQQ==" on the exact inline image part.
        assert_eq!(inline_img.body.replace('\n', ""), "UE5HREFUQQ==");

        let attachment_part = &tree.parts[1];
        assert_eq!(attachment_part.media_type, case.input.attachments[0].content_type);
        assert!(attachment_part.body.contains(&case.out.attachments[0].body));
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
            .send(
                Message::new()
                    .subject("Empty Template")
                    .with(resend::Template::new("welcome-template"))
                    .inlined(),
            )
            .await
            .expect("send empty-body message");

        inliner_fake.assert_nothing_inlined();
        let sent = mail_fake.sent::<Inlined<Message>>();
        assert_eq!(sent.len(), 1);
        assert!(sent[0].html().is_none());
        assert!(sent[0].text().is_none());
        assert_eq!(sent[0].subject(), "Empty Template");
        let tpl: Option<resend::Template> = sent[0].option().expect("read resend template");
        assert!(
            tpl.is_some(),
            "empty-body message must preserve Resend template option"
        );
    })
    .await;
}
