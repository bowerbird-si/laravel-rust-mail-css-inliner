//! Quick start: the README shows this program, and CI builds and runs it.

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
    assert!(inlined.contains("font-size: 24px"));
    assert!(inlined.contains("background-color: #1d4ed8"));
    assert!(inlined.contains("@media (max-width: 600px)"));
    println!("{inlined}");
    Ok(())
}
