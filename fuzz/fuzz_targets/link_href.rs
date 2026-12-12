#![no_main]

use std::fs;
use std::sync::LazyLock;

use laravel_rust_mail_css_inliner_core::CssInliner;
use libfuzzer_sys::fuzz_target;

const CANARY: &str = "CANARY_SECRET_TOKEN_9F2A";

struct Sandbox {
    _dir: tempfile::TempDir,
    inliner: CssInliner,
}

static SANDBOX: LazyLock<Sandbox> = LazyLock::new(|| {
    let dir = tempfile::tempdir().expect("tempdir");
    let allowed = dir.path().join("allowed");
    fs::create_dir_all(&allowed).expect("mkdir allowed");
    fs::write(allowed.join("ok.css"), "p { color: #111111; }").expect("write ok.css");
    fs::write(
        dir.path().join("secret.css"),
        format!("body {{ content: \"{CANARY}\"; }}"),
    )
    .expect("write secret.css");
    let inliner = CssInliner::builder()
        .allowed_link_dir(&allowed)
        .max_html_bytes(32 * 1024)
        .max_css_bytes(16 * 1024)
        .max_link_tags(4)
        .build()
        .expect("build sandbox inliner");
    Sandbox { _dir: dir, inliner }
});

fuzz_target!(|data: &[u8]| {
    let Ok(raw_href) = std::str::from_utf8(data) else {
        return;
    };
    if raw_href.len() > 2048 {
        return;
    }

    let escaped = raw_href
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let html = format!(
        r#"<!DOCTYPE html><html><head><link rel="stylesheet" href="{escaped}"></head><body><p>Test</p></body></html>"#
    );

    if let Ok(out) = SANDBOX.inliner.inline(&html) {
        assert!(
            !out.contains(CANARY),
            "escaped sandbox directory for href: {raw_href:?}"
        );
    }
});
