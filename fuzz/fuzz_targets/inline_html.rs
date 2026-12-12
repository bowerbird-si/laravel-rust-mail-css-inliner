#![no_main]

use laravel_rust_mail_css_inliner_core::{CssInliner, LinkPolicy};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(input) = std::str::from_utf8(data) else {
        return;
    };

    // Split input on NUL so both HTML and extra CSS are exercised.
    let (html, extra_css) = input.split_once('\0').unwrap_or((input, ""));

    // Reject policy must never panic and must enforce tight bounds.
    if let Ok(inliner) = CssInliner::builder()
        .max_html_bytes(64 * 1024)
        .max_css_bytes(32 * 1024)
        .max_link_tags(8)
        .link_policy(LinkPolicy::Reject)
        .build()
    {
        let _ = inliner.inline_with_css(html, extra_css);
    }

    // Ignore policy must never panic or attempt I/O.
    if let Ok(inliner) = CssInliner::builder()
        .max_html_bytes(64 * 1024)
        .max_css_bytes(32 * 1024)
        .link_policy(LinkPolicy::Ignore)
        .build()
    {
        let _ = inliner.inline_with_css(html, extra_css);
    }
});
