# Troubleshooting

Diagnose common configuration, stylesheet link, size-limit, cascade, and Laravel for Rust integration errors.

## `Error::DisallowedStylesheetPath`

**Symptom:** Inlining fails with `stylesheet link path '...' is not allowed`.

**Cause:** Under the default `LinkPolicy::Reject`, the HTML document contains a `<link rel="stylesheet" href="...">` whose target is missing, blank, absolute, uses `..`, follows a symlink outside configured directories, or `allowed_link_dirs` is empty.

**Fix:**
- To inline local linked stylesheets, configure `allowed_link_dir("path/to/email/css")` and use a relative `href` inside that directory.
- To skip `<link rel="stylesheet">` tags and keep them in `<head>`, set `LinkPolicy::Ignore`.
- For shared styles across every email, move the path to `MailCssInlinerConfig::css_file(...)` instead of a `<link>` tag.

## `Error::RemoteStylesheetDisabled`

**Symptom:** Inlining fails with `remote stylesheet loading is disabled for href '...'`.

**Cause:** The HTML contains a `<link rel="stylesheet">` pointing to `http://`, `https://`, `//`, `file://`, `data:`, or another URI scheme, and no custom `StylesheetLoader` is installed.

**Fix:**
- If the link is an external webfont stylesheet meant for email clients to load directly, set `LinkPolicy::Ignore`.
- If you want the CSS inlined, save the stylesheet locally and pass it via `css_file(...)` or `allowed_link_dir(...)`.
- If you must fetch external stylesheets dynamically, implement `StylesheetLoader` with an explicit host allowlist and timeout.

## `Error::HtmlTooLarge` or `Error::CssTooLarge`

**Symptom:** Building the inliner or calling `inline` returns `HTML input size (...) exceeds limit` or `CSS size (...) exceeds limit`.

**Cause:** The input HTML exceeded `max_html_bytes` (default 2 MiB) or the combined CSS across configured files, `<link>` tags, and per-call extra CSS exceeded `max_css_bytes` (default 1 MiB).

**Fix:**
- Trim unused framework CSS from email bundles; email clients clip messages above ~102 KB anyway.
- If you legitimately process larger inputs, raise `MAIL_CSS_INLINER_MAX_HTML_BYTES` or `MAIL_CSS_INLINER_MAX_CSS_BYTES` (or the corresponding builder method).

## `Error::TooManyStylesheetLinks`

**Symptom:** Inlining fails with `document contains N stylesheet link tags, exceeding limit (M)`.

**Cause:** The HTML document has more `<link rel="stylesheet">` tags than `max_link_tags` (default 32).

**Fix:** Combine stylesheets into fewer files or raise `MAIL_CSS_INLINER_MAX_LINK_TAGS`.

## Application fails to boot with `ConfigError` or `Error::Io`

**Symptom:** `app.boot().await` fails during startup.

**Cause:** `MailCssInlinerServiceProvider::boot` checks that `max_html_bytes` and `max_css_bytes` are non-zero and that every configured `css_file` and `allowed_link_dir` exists, is readable, and is valid UTF-8.

**Fix:** Verify the paths in `MAIL_CSS_INLINER_CSS_FILES` and `MAIL_CSS_INLINER_ALLOWED_LINK_DIRS` relative to the process working directory, or use absolute paths.

## `@media` rules did not appear in `style="..."`

**Symptom:** Responsive rules inside `@media (max-width: 600px)` are not copied into element `style` attributes.

**Cause:** Inline `style` attributes cannot express media queries in HTML or CSS. By default (`keep_style_tags = true`), `<style>` blocks stay in `<head>` so clients that support `@media` still apply them.

**Fix:** Keep `keep_style_tags = true` (the default) and place default desktop/mobile-first rules outside `@media` blocks.

## `Message::with(...)` transport options disappeared

**Symptom:** A Resend topic or template added with `Message::with(...)` is missing after `.inlined()`.

**Cause:** `Inlined<M>` and `MailCssInliner::inline_message` rebuild a `Message` from `laravel::mail::Email`, which does not expose arbitrary transport options in `laravel-rust` 0.5.

**Fix:** Inline the HTML body via `MailCssInliner::inline_html` or `inline_view` before building the `Message`, or attach `.with(...)` to the `Message` returned by `MailCssInliner::inline_message`.

## `testing::fake()` returns a 500 error

**Symptom:** Calling `testing::fake().await` fails with `mail CSS inliner fake may only be installed when APP_ENV=testing`.

**Cause:** The fake refuses to run outside `APP_ENV=testing` so test helpers cannot silently bypass inlining in production.

**Fix:** Set `APP_ENV=testing` in your test application's `.with_envs([("APP_ENV", "testing")])`.
