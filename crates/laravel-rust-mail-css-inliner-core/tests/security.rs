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
