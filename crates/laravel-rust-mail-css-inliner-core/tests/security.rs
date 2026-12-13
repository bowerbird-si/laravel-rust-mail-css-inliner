//! Security and resource-bound tests for `laravel-rust-mail-css-inliner-core`.

#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::fs;
use std::sync::Arc;

use laravel_rust_mail_css_inliner_core::{CssInliner, Error, LinkPolicy, StylesheetLoader};

#[test]
fn rejects_local_link_when_no_allowed_dirs_configured() {
    let dir = tempfile::tempdir().expect("tempdir");
    let css = dir.path().join("theme.css");
    fs::write(&css, "p { color: red; }").expect("write css");

    let inliner = CssInliner::new();
    let html = format!(
        r#"<html><head><link rel="stylesheet" href="{}"></head><body><p>Hi</p></body></html>"#,
        css.display()
    );
    let err = inliner
        .inline(&html)
        .expect_err("unconfigured link path must be rejected");
    assert!(
        matches!(err, Error::DisallowedStylesheetPath { .. }),
        "expected DisallowedStylesheetPath, got {err:?}"
    );
}

#[test]
fn rejects_path_traversal_outside_allowed_dir() {
    let outer = tempfile::tempdir().expect("tempdir");
    let allowed = outer.path().join("styles");
    fs::create_dir_all(&allowed).expect("mkdir");
    fs::write(outer.path().join("secret.css"), "body { color: red; }").expect("write secret");

    let inliner = CssInliner::builder()
        .allowed_link_dir(&allowed)
        .build()
        .expect("build");

    for href in [
        "../secret.css",
        "./../secret.css",
        "sub/../../secret.css",
        "..\\secret.css",
    ] {
        let html = format!(
            r#"<html><head><link rel="stylesheet" href="{href}"></head><body><p>Hi</p></body></html>"#
        );
        let err = inliner.inline(&html).expect_err("traversal must be rejected");
        assert!(
            matches!(err, Error::DisallowedStylesheetPath { .. }),
            "href `{href}` expected DisallowedStylesheetPath, got {err:?}"
        );
    }
}

#[test]
fn rejects_absolute_path_even_when_inside_allowed_dir() {
    let dir = tempfile::tempdir().expect("tempdir");
    let css = dir.path().join("ok.css");
    fs::write(&css, "p { color: green; }").expect("write css");

    let inliner = CssInliner::builder()
        .allowed_link_dir(dir.path())
        .build()
        .expect("build");

    let html = format!(
        r#"<html><head><link rel="stylesheet" href="{}"></head><body><p>Hi</p></body></html>"#,
        css.display()
    );
    let err = inliner
        .inline(&html)
        .expect_err("absolute link href must be rejected");
    assert!(matches!(err, Error::DisallowedStylesheetPath { .. }));
}

#[test]
fn rejects_windows_drive_paths_as_disallowed_paths() {
    let dir = tempfile::tempdir().expect("tempdir");
    let inliner = CssInliner::builder()
        .allowed_link_dir(dir.path())
        .build()
        .expect("build");

    for href in [r"C:\styles\ok.css", "c:/styles/ok.css", "Z:relative.css"] {
        let html = format!(
            r#"<html><head><link rel="stylesheet" href="{href}"></head><body><p>Hi</p></body></html>"#
        );
        let err = inliner
            .inline(&html)
            .expect_err("drive-qualified link must be rejected");
        assert!(
            matches!(err, Error::DisallowedStylesheetPath { .. }),
            "href `{href}` expected DisallowedStylesheetPath, got {err:?}"
        );
    }
}

#[cfg(target_os = "linux")]
#[test]
fn refuses_existing_stylesheets_with_windows_device_name_components() {
    let dir = tempfile::tempdir().expect("tempdir");
    fs::create_dir(dir.path().join("AUX")).expect("create reserved-name directory");
    let inliner = CssInliner::builder()
        .allowed_link_dir(dir.path())
        .build()
        .expect("build");

    for href in ["con.css", "com1 .css", "AUX/theme.css"] {
        let path = dir.path().join(href);
        fs::write(&path, "p { color: green; }").expect("write linked stylesheet");

        let html = format!(r#"<link rel="stylesheet" href="{href}"><p>Hi</p>"#);
        let err = inliner
            .inline(&html)
            .expect_err("reserved names must be rejected on Linux");
        assert!(
            matches!(err, Error::DisallowedStylesheetPath { .. }),
            "href `{href}` expected DisallowedStylesheetPath, got {err:?}"
        );
    }
}

#[cfg(unix)]
#[test]
fn rejects_symlink_escaping_allowed_dir() {
    use std::os::unix::fs::symlink;

    let outer = tempfile::tempdir().expect("tempdir");
    let allowed = outer.path().join("styles");
    fs::create_dir_all(&allowed).expect("mkdir");
    let secret = outer.path().join("secret.css");
    fs::write(&secret, "body { color: red; }").expect("write secret");
    symlink(&secret, allowed.join("escape.css")).expect("symlink");

    let inliner = CssInliner::builder()
        .allowed_link_dir(&allowed)
        .build()
        .expect("build");

    let html = r#"<html><head><link rel="stylesheet" href="escape.css"></head><body><p>Hi</p></body></html>"#;
    let err = inliner
        .inline(html)
        .expect_err("escaping symlink must be rejected");
    assert!(matches!(err, Error::DisallowedStylesheetPath { .. }));
}

#[test]
fn rejects_remote_and_scheme_stylesheets_by_default() {
    let dir = tempfile::tempdir().expect("tempdir");
    let inliner = CssInliner::builder()
        .allowed_link_dir(dir.path())
        .build()
        .expect("build");

    for href in [
        "https://example.test/style.css",
        "http://127.0.0.1/internal.css",
        "//example.test/style.css",
        "file:///etc/passwd",
        "data:text/css,body{color:red}",
        "javascript:void(0)",
    ] {
        let html = format!(
            r#"<html><head><link rel="stylesheet" href="{href}"></head><body><p>Hi</p></body></html>"#
        );
        let err = inliner
            .inline(&html)
            .expect_err("remote/scheme link must be rejected");
        assert!(
            matches!(err, Error::RemoteStylesheetDisabled { .. }),
            "href `{href}` expected RemoteStylesheetDisabled, got {err:?}"
        );
    }
}

#[test]
fn link_policy_ignore_skips_links_without_reading_and_preserves_them() {
    let inliner = CssInliner::builder()
        .link_policy(LinkPolicy::Ignore)
        .css("p { color: navy; }")
        .build()
        .expect("build");

    let html = r#"<!DOCTYPE html><html><head><link rel="stylesheet" href="https://example.test/fonts.css"><link rel="stylesheet" href="/etc/passwd"></head><body><p>Hi</p></body></html>"#;
    let out = inliner.inline(html).expect("ignore policy succeeds");
    assert!(out.contains("color: navy"));
    assert!(out.contains("https://example.test/fonts.css"));
    assert!(out.contains("/etc/passwd"));
}

#[test]
fn enforces_html_size_limit() {
    let inliner = CssInliner::builder().max_html_bytes(64).build().expect("build");

    let html = format!("<p>{}</p>", "a".repeat(100));
    let err = inliner.inline(&html).expect_err("oversized HTML must fail");
    assert!(matches!(
        err,
        Error::HtmlTooLarge {
            actual,
            limit: 64
        } if actual > 64
    ));
}

#[test]
fn enforces_css_size_limit_across_configured_linked_and_extra() {
    let dir = tempfile::tempdir().expect("tempdir");
    let big = dir.path().join("big.css");
    fs::write(&big, format!("p {{ content: \"{}\"; }}", "x".repeat(200))).expect("write");

    // Configured CSS file exceeding limit fails at build time.
    let err = CssInliner::builder()
        .max_css_bytes(64)
        .css_file(&big)
        .build()
        .expect_err("oversized configured css file must fail");
    assert!(matches!(err, Error::CssTooLarge { limit: 64, .. }));

    // Linked CSS file exceeding limit fails during inline().
    let inliner = CssInliner::builder()
        .max_css_bytes(64)
        .allowed_link_dir(dir.path())
        .build()
        .expect("build");
    let err = inliner
        .inline(r#"<html><head><link rel="stylesheet" href="big.css"></head><body><p>Hi</p></body></html>"#)
        .expect_err("oversized linked css must fail");
    assert!(matches!(err, Error::CssTooLarge { limit: 64, .. }));

    // Per-call extra CSS exceeding limit fails.
    let err = inliner
        .inline_with_css("<p>Hi</p>", &"a".repeat(100))
        .expect_err("oversized extra css must fail");
    assert!(matches!(err, Error::CssTooLarge { limit: 64, .. }));
}

#[test]
fn enforces_max_link_tags_limit() {
    let dir = tempfile::tempdir().expect("tempdir");
    fs::write(dir.path().join("a.css"), "p { color: red; }").expect("write");

    let inliner = CssInliner::builder()
        .allowed_link_dir(dir.path())
        .max_link_tags(2)
        .build()
        .expect("build");

    let html = r#"<html><head>
        <link rel="stylesheet" href="a.css">
        <link rel="stylesheet" href="a.css">
        <link rel="stylesheet" href="a.css">
    </head><body><p>Hi</p></body></html>"#;

    let err = inliner.inline(html).expect_err("too many links must fail");
    assert!(matches!(
        err,
        Error::TooManyStylesheetLinks { count: 3, limit: 2 }
    ));
}

#[test]
fn ignores_link_tags_inside_comments_and_raw_elements() {
    let inliner = CssInliner::new();
    let html = r#"<!DOCTYPE html><html><head>
        <!-- <link rel="stylesheet" href="https://example.test/evil.css"> -->
        <style>/* <link rel="stylesheet" href="/etc/passwd"> */ p { color: green; }</style>
        <title><link rel="stylesheet" href="/etc/passwd"></title>
    </head><body>
        <textarea><link rel="stylesheet" href="https://example.test/evil.css"></textarea>
        <p>Safe</p>
    </body></html>"#;

    let out = inliner.inline(html).expect("fake links must be ignored");
    assert!(out.contains("color: green"));
}

#[test]
fn rejects_directory_as_configured_css_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    let err = CssInliner::builder()
        .css_file(dir.path())
        .build()
        .expect_err("directory as css file must fail");
    assert!(matches!(err, Error::InvalidConfigPath { .. }));
}

#[test]
fn rejects_sibling_directory_with_matching_prefix() {
    let outer = tempfile::tempdir().expect("tempdir");
    let allowed = outer.path().join("styles");
    let sibling = outer.path().join("styles-secret");
    fs::create_dir_all(&allowed).expect("mkdir allowed");
    fs::create_dir_all(&sibling).expect("mkdir sibling");
    let secret = sibling.join("leak.css");
    fs::write(&secret, "body { color: red; }").expect("write secret");

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink(&secret, allowed.join("via-prefix.css")).expect("symlink");

        let inliner = CssInliner::builder()
            .allowed_link_dir(&allowed)
            .build()
            .expect("build");

        let html = r#"<html><head><link rel="stylesheet" href="via-prefix.css"></head><body><p>Hi</p></body></html>"#;
        let err = inliner
            .inline(html)
            .expect_err("symlink into prefix-matching sibling dir must be rejected");
        assert!(matches!(err, Error::DisallowedStylesheetPath { .. }));
    }
}

#[test]
fn rejects_missing_and_empty_href_on_stylesheet_link() {
    let dir = tempfile::tempdir().expect("tempdir");
    let inliner = CssInliner::builder()
        .allowed_link_dir(dir.path())
        .build()
        .expect("build");

    for html in [
        r#"<html><head><link rel="stylesheet"></head><body><p>Hi</p></body></html>"#,
        r#"<html><head><link rel="stylesheet" href=""></head><body><p>Hi</p></body></html>"#,
        r#"<html><head><link rel="stylesheet" href="   "></head><body><p>Hi</p></body></html>"#,
    ] {
        let err = inliner
            .inline(html)
            .expect_err("missing or blank href must fail closed");
        assert!(matches!(err, Error::DisallowedStylesheetPath { .. }));
    }
}

#[test]
fn custom_loader_cannot_bypass_max_css_bytes() {
    struct OversizedLoader;

    impl StylesheetLoader for OversizedLoader {
        fn load(&self, _href: &str, _max_bytes: usize) -> Result<String, Error> {
            Ok("p { color: red; }".repeat(20))
        }
    }

    let inliner = CssInliner::builder()
        .max_css_bytes(32)
        .stylesheet_loader(Arc::new(OversizedLoader))
        .build()
        .expect("build");

    let err = inliner
        .inline(r#"<html><head><link rel="stylesheet" href="a.css"></head><body><p>Hi</p></body></html>"#)
        .expect_err("oversized custom loader output must fail");
    assert!(matches!(err, Error::CssTooLarge { limit: 32, .. }));
}

#[test]
fn rejects_css_property_name_attribute_injection_across_all_sources() {
    let inliner = CssInliner::new();

    // 1. Escaped quote inside <style> block property name.
    let style_attack = r#"<!DOCTYPE html><html><head><style>p { \22\20 onclick\3d alert\28 1\29\20 x\22 : 1; }</style></head><body><p>Hi</p></body></html>"#;
    let err = inliner
        .inline(style_attack)
        .expect_err("escaped quote in <style> property name must fail closed");
    assert!(matches!(err, Error::UnsafeCssPropertyName), "got {err:?}");

    // 2. Escaped quote inside configured/extra CSS property name.
    let err = inliner
        .inline_with_css(
            "<!DOCTYPE html><html><body><p>Hi</p></body></html>",
            r#"p { \22\20 onmouseover\3d alert\28 1\29\20 x\22 : 1; }"#,
        )
        .expect_err("escaped quote in extra CSS property name must fail closed");
    assert!(matches!(err, Error::UnsafeCssPropertyName), "got {err:?}");

    // 3. Escaped quote inside existing inline style="..." property name.
    let inline_attack = r#"<!DOCTYPE html><html><head><style>p { color: red; }</style></head><body><p style="\22\20 onclick\3d alert\28 1\29\20 x\22 : 1">Hi</p></body></html>"#;
    let err = inliner
        .inline(inline_attack)
        .expect_err("escaped quote in inline style property name must fail closed");
    assert!(matches!(err, Error::UnsafeCssPropertyName), "got {err:?}");

    // 4. Escaped quote inside nested @media rule.
    let media_attack = r#"<!DOCTYPE html><html><head><style>@media screen { p { \22\20 onclick\3d 1\22 : 1; } }</style></head><body><p>Hi</p></body></html>"#;
    let err = inliner
        .inline(media_attack)
        .expect_err("escaped quote inside @media must fail closed");
    assert!(matches!(err, Error::UnsafeCssPropertyName), "got {err:?}");

    // 5. Escaped quote inside configured CSS fails at build().
    let err = CssInliner::builder()
        .css(r#"p { \22\20 onfocus\3d 1\22 : 1; }"#)
        .build()
        .expect_err("unsafe configured CSS must fail at build");
    assert!(matches!(err, Error::UnsafeCssPropertyName), "got {err:?}");

    // 6. Descendant <style> inside an ancestor marked data-css-inline="ignore" must still be validated.
    let descendant_attack = r#"<!DOCTYPE html><html><body><div data-css-inline="ignore"><style>p { \22\20 onclick\3d 1\22 : 1; }</style></div><p>Hi</p></body></html>"#;
    let err = inliner
        .inline(descendant_attack)
        .expect_err("descendant <style> inside ignored ancestor must fail closed");
    assert!(matches!(err, Error::UnsafeCssPropertyName), "got {err:?}");

    // 7. Benign quoted values (font families) still succeed and introduce no extra attributes.
    let benign = r#"<!DOCTYPE html><html><head><style>p { font-family: "Helvetica Neue", Arial; }</style></head><body><p>Safe</p></body></html>"#;
    let out = inliner.inline(benign).expect("benign quoted value succeeds");
    assert!(out.contains("Helvetica Neue"));
    assert!(!out.contains("onclick"));
}

#[test]
fn prescan_handles_html5_comment_endings_and_empty_css_at_boundary() {
    let mut wide_tag = String::from("<div");
    for i in 0..30 {
        wide_tag.push_str(&format!(" a{i}=\"1\""));
    }
    wide_tag.push_str("></div>");

    let inliner = CssInliner::builder()
        .max_attributes_per_tag(10)
        .build()
        .expect("build");

    for prefix in ["<!-->", "<!--->", "<!-- comment --!>"] {
        let html = format!("{prefix}{wide_tag}");
        let err = inliner
            .inline(&html)
            .expect_err("HTML5 comment ending must not blind attribute limit");
        assert!(
            matches!(err, Error::TooManyTagAttributes { limit: 10, .. }),
            "prefix `{prefix}` expected TooManyTagAttributes, got {err:?}"
        );
    }

    // Empty CSS chunks at exact `max_css_bytes` boundary must not fail on phantom separator bytes.
    let exact = CssInliner::builder()
        .max_css_bytes(10)
        .css("p{color:a}")
        .css("")
        .build()
        .expect("empty second chunk fits at exact 10-byte boundary");
    let out = exact
        .inline_with_css("<p>x</p>", "")
        .expect("empty extra css fits at exact 10-byte boundary");
    assert!(out.contains("color: a"));
}

#[test]
fn enforces_nesting_depth_elements_attributes_css_rules_and_output_bounds() {
    // Deep HTML nesting fails before recursive serialization.
    let nested = format!("{}text{}", "<div>".repeat(80), "</div>".repeat(80));
    let inliner = CssInliner::builder()
        .max_nesting_depth(32)
        .build()
        .expect("build");
    let err = inliner.inline(&nested).expect_err("deep nesting must fail");
    assert!(matches!(err, Error::HtmlNestingTooDeep { limit: 32, .. }));

    // Too many HTML elements fail during linear prescan.
    let many_els = "<p>x</p>".repeat(60);
    let inliner = CssInliner::builder().max_elements(50).build().expect("build");
    let err = inliner
        .inline(&many_els)
        .expect_err("too many elements must fail");
    assert!(matches!(err, Error::TooManyHtmlElements { limit: 50, .. }));

    // Too many attributes on a single tag fail during linear prescan.
    let mut wide_tag = String::from("<div");
    for i in 0..40 {
        wide_tag.push_str(&format!(" data-a{i}=\"1\""));
    }
    wide_tag.push_str("></div>");
    let inliner = CssInliner::builder()
        .max_attributes_per_tag(20)
        .build()
        .expect("build");
    let err = inliner
        .inline(&wide_tag)
        .expect_err("too many attributes must fail");
    assert!(matches!(err, Error::TooManyTagAttributes { limit: 20, .. }));

    // Too many CSS rules fail before selector matching.
    let many_rules = (0..30)
        .map(|i| format!(".c{i} {{ color: red; }}"))
        .collect::<Vec<_>>()
        .join("\n");
    let inliner = CssInliner::builder().max_css_rules(10).build().expect("build");
    let err = inliner
        .inline_with_css("<p>x</p>", &many_rules)
        .expect_err("too many rules must fail");
    assert!(matches!(err, Error::TooManyCssRules { limit: 10, .. }));

    // Too many CSS declarations fail before selector matching.
    let many_decls = format!(
        "p {{ {} }}",
        (0..30)
            .map(|i| format!("--p{i}: 1px;"))
            .collect::<Vec<_>>()
            .join(" ")
    );
    let inliner = CssInliner::builder()
        .max_css_declarations(10)
        .build()
        .expect("build");
    let err = inliner
        .inline_with_css("<p>x</p>", &many_decls)
        .expect_err("too many declarations must fail");
    assert!(matches!(err, Error::TooManyCssDeclarations { limit: 10, .. }));

    // Output amplification fails during streaming write.
    let amplified_html = format!("<html><body>{}</body></html>", "<p>x</p>".repeat(50));
    let wide_css =
        "p { background-color: #ffffff; border: 1px solid #cccccc; padding: 12px 16px; margin: 10px 20px; }";
    let inliner = CssInliner::builder()
        .max_output_bytes(512)
        .build()
        .expect("build");
    let err = inliner
        .inline_with_css(&amplified_html, wide_css)
        .expect_err("output amplification must fail");
    assert!(matches!(err, Error::OutputTooLarge { limit: 512 }));
}

#[test]
fn enforces_exact_css_byte_boundary_including_separators() {
    // Two 10-byte CSS chunks joined with 1-byte '\n' = 21 bytes total.
    let chunk_a = "p{color:a}"; // 10 bytes
    let chunk_b = "a{color:b}"; // 10 bytes
    assert_eq!(chunk_a.len(), 10);
    assert_eq!(chunk_b.len(), 10);

    // Limit of 20 bytes must reject because the inserted '\n' makes 21 bytes.
    let err = CssInliner::builder()
        .max_css_bytes(20)
        .css(chunk_a)
        .css(chunk_b)
        .build()
        .expect_err("20-byte budget must reject two 10-byte chunks + newline");
    assert!(matches!(
        err,
        Error::CssTooLarge {
            actual: 21,
            limit: 20
        }
    ));

    // Limit of 21 bytes succeeds.
    let inliner = CssInliner::builder()
        .max_css_bytes(21)
        .css(chunk_a)
        .css(chunk_b)
        .build()
        .expect("21-byte budget fits both chunks plus newline");
    assert_eq!(inliner.configured_css().len(), 21);

    // Adding a 1-byte extra CSS chunk plus '\n' exceeds 21 bytes.
    let err = inliner
        .inline_with_css("<p>x</p>", " ")
        .expect_err("extra css + separator must exceed 21 bytes");
    assert!(matches!(err, Error::CssTooLarge { limit: 21, .. }));
}

#[cfg(unix)]
#[test]
fn fifo_paths_fail_immediately_without_blocking() {
    use std::process::Command;
    use std::sync::mpsc;
    use std::time::Duration;

    let dir = tempfile::tempdir().expect("tempdir");
    let fifo = dir.path().join("pipe.css");
    let status = Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .expect("mkfifo must be available on Unix");
    assert!(status.success(), "mkfifo failed");

    let dir_path = dir.path().to_path_buf();
    let fifo_path = fifo.clone();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        // 1. Configured css_file pointing to a FIFO must fail immediately without hanging.
        let cfg_err = CssInliner::builder()
            .css_file(&fifo_path)
            .build()
            .expect_err("FIFO configured CSS file must be rejected");
        assert!(
            matches!(cfg_err, Error::InvalidConfigPath { .. }),
            "expected InvalidConfigPath for FIFO css_file, got {cfg_err:?}"
        );

        // 2. Linked <link rel="stylesheet" href="pipe.css"> inside allowed dir must fail without hanging.
        let inliner = CssInliner::builder()
            .allowed_link_dir(&dir_path)
            .build()
            .expect("build");
        let html =
            r#"<html><head><link rel="stylesheet" href="pipe.css"></head><body><p>Hi</p></body></html>"#;
        let link_err = inliner
            .inline(html)
            .expect_err("FIFO linked stylesheet must be rejected");
        assert!(
            matches!(link_err, Error::DisallowedStylesheetPath { .. }),
            "expected DisallowedStylesheetPath for FIFO link, got {link_err:?}"
        );
        let _ = tx.send(());
    });

    rx.recv_timeout(Duration::from_secs(2))
        .expect("FIFO opens must fail promptly without blocking");
}
