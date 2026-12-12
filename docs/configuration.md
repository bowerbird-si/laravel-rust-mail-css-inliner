# Configuration

Configure CSS files, allowed stylesheet link directories, output flags, and size limits through environment variables or `MailCssInlinerConfig`.

## Environment variables

`MailCssInlinerServiceProvider` discovers `MailCssInlinerConfig` from the environment on startup. Every setting has a safe default, so the provider boots with no variables set.

| Environment variable | Struct field | Default | Meaning |
| --- | --- | --- | --- |
| `MAIL_CSS_INLINER_CSS_FILES` | `css_files` | `[]` | Comma-separated CSS file paths always included during inlining (PHP: `css-inliner.css-files`) |
| `MAIL_CSS_INLINER_ALLOWED_LINK_DIRS` | `allowed_link_dirs` | `[]` | Comma-separated base directories allowed for `<link rel="stylesheet">` resolution |
| `MAIL_CSS_INLINER_KEEP_STYLE_TAGS` | `keep_style_tags` | `true` | Keep `<style>` blocks in the output so `@media` queries remain active |
| `MAIL_CSS_INLINER_KEEP_LINK_TAGS` | `keep_link_tags` | `false` | Keep `<link rel="stylesheet">` tags in the output after inlining |
| `MAIL_CSS_INLINER_KEEP_CLASSES` | `keep_classes` | `true` | Keep `class` attributes on HTML elements |
| `MAIL_CSS_INLINER_KEEP_IDS` | `keep_ids` | `true` | Keep `id` attributes on HTML elements |
| `MAIL_CSS_INLINER_MINIFY_CSS` | `minify_css` | `false` | Omit trailing semicolons and spaces between properties and values |
| `MAIL_CSS_INLINER_MAX_HTML_BYTES` | `max_html_bytes` | `2097152` (2 MiB) | Maximum byte length of input HTML |
| `MAIL_CSS_INLINER_MAX_OUTPUT_BYTES` | `max_output_bytes` | `4194304` (4 MiB) | Maximum byte length of serialized output HTML |
| `MAIL_CSS_INLINER_MAX_CSS_BYTES` | `max_css_bytes` | `1048576` (1 MiB) | Maximum combined byte length of configured, linked, and extra CSS (including newline separators) |
| `MAIL_CSS_INLINER_MAX_LINK_TAGS` | `max_link_tags` | `32` | Maximum `<link rel="stylesheet">` tags processed per document |
| `MAIL_CSS_INLINER_MAX_NESTING_DEPTH` | `max_nesting_depth` | `128` | Maximum HTML element nesting depth |
| `MAIL_CSS_INLINER_MAX_ELEMENTS` | `max_elements` | `10000` | Maximum HTML elements per document |
| `MAIL_CSS_INLINER_MAX_ATTRIBUTES_PER_TAG` | `max_attributes_per_tag` | `128` | Maximum attributes on any single HTML start tag |
| `MAIL_CSS_INLINER_MAX_CSS_RULES` | `max_css_rules` | `2000` | Maximum CSS rules/selectors across all CSS sources |
| `MAIL_CSS_INLINER_MAX_CSS_DECLARATIONS` | `max_css_declarations` | `10000` | Maximum CSS declarations across all sources and inline styles |

Example `.env` configuration:

```dotenv
MAIL_CSS_INLINER_CSS_FILES=resources/css/mail-base.css,resources/css/mail-brand.css
MAIL_CSS_INLINER_ALLOWED_LINK_DIRS=resources/css/mail
MAIL_CSS_INLINER_KEEP_STYLE_TAGS=true
```

## Configuring in code

Use `ApplicationBuilder::with_config` to add paths, adjust bounds, or set `LinkPolicy`:

```rust
use laravel::Application;
use laravel_rust_mail_css_inliner::{
    LinkPolicy, MailCssInlinerConfig, MailCssInlinerServiceProvider,
};

fn configure_app() -> laravel::foundation::ApplicationBuilder {
    Application::configure()
        .with_providers(|providers| {
            providers.add(MailCssInlinerServiceProvider::new());
        })
        .with_config(|config, _env| {
            let section = config.section_mut::<MailCssInlinerConfig>();
            section
                .css_file("resources/css/mail-base.css")
                .css_file("resources/css/mail-theme.css")
                .allowed_link_dir("resources/css/mail")
                .link_policy(LinkPolicy::Reject);
            section.max_html_bytes = 512 * 1024;
            section.max_css_bytes = 256 * 1024;
            section.max_link_tags = 8;
        })
}
```

Files from `MAIL_CSS_INLINER_CSS_FILES` are loaded first, followed by paths added with `css_file(...)`, in the order given. Later rules override earlier rules on equal selector specificity.

## Link policy

`LinkPolicy` controls what happens when an HTML document contains `<link rel="stylesheet" href="...">`:

- `LinkPolicy::Reject` (default): resolves local relative paths strictly inside `allowed_link_dirs` (or via a custom `StylesheetLoader`), strips resolved `<link rel="stylesheet">` tags, and returns an error for any remote URL or disallowed path.
- `LinkPolicy::Ignore`: does not read `<link rel="stylesheet">` targets from disk or network and leaves those `<link>` tags untouched in the serialized HTML. Configured CSS files and `<style>` blocks are still inlined.

Non-stylesheet `<link>` elements (such as `<link itemprop="target" href="...">` or `<link rel="icon" href="...">`) are always left untouched under both policies.

## Boot validation

During `ServiceProvider::boot`, `MailCssInlinerServiceProvider`:

1. Validates `MailCssInlinerConfig::validate()`, failing with `ConfigError` if `max_html_bytes == 0`, `max_css_bytes == 0`, or a configured path is empty or contains a NUL byte.
2. Verifies that every configured `css_file` is a readable UTF-8 regular file within `max_css_bytes` and that every configured `allowed_link_dir` exists and is a directory.

If validation fails, the application refuses to boot rather than failing later on the first outgoing email.

## Core crate options

When using `laravel-rust-mail-css-inliner-core` directly, configure the same settings through `CssInliner::builder()` or `InlinerOptions`:

```rust
use laravel_rust_mail_css_inliner_core::{CssInliner, LinkPolicy};

fn make_inliner() -> Result<CssInliner, laravel_rust_mail_css_inliner_core::Error> {
    CssInliner::builder()
        .css("p { color: #1f2937; }")
        .keep_style_tags(true)
        .keep_link_tags(false)
        .max_html_bytes(1024 * 1024)
        .max_css_bytes(256 * 1024)
        .max_link_tags(16)
        .link_policy(LinkPolicy::Reject)
        .build()
}
```
