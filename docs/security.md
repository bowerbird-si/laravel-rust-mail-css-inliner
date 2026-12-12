# Security

Review the trust boundaries, path containment checks, disabled network access, and resource bounds enforced by `laravel-rust-mail-css-inliner`.

## Trust boundaries

- **Trusted:** Operator-supplied configuration (`MailCssInlinerConfig`, `CssInlinerBuilder`), including explicit `css_files` paths and explicit `allowed_link_dirs` roots.
- **Untrusted or semi-trusted:** Rendered HTML email bodies (which may interpolate user names, messages, or third-party markup), `<style>` blocks inside those bodies, and `<link rel="stylesheet" href="...">` attributes inside HTML.

## Controls built into the package

### No ambient filesystem or network access in the CSS engine

`laravel-rust-mail-css-inliner-core` compiles `css-inline` with `default-features = false` (neither its `file` nor `http` feature is enabled) and always sets `load_remote_stylesheets = false`. The underlying engine never opens files or sockets.

### Strict `<link rel="stylesheet">` containment

- **Disabled by default:** `allowed_link_dirs` is empty and `link_policy` defaults to `LinkPolicy::Reject`. Any `<link rel="stylesheet">` in an HTML document fails closed with `Error::DisallowedStylesheetPath` or `Error::RemoteStylesheetDisabled`.
- **Remote URLs blocked by default:** `http://`, `https://`, protocol-relative `//`, `file://`, `data:`, and all other RFC 3986 URI schemes are rejected with `Error::RemoteStylesheetDisabled`.
- **Path validation and canonicalization:** When `allowed_link_dirs` is configured, every `href` is checked before filesystem access: empty strings, control characters, NUL bytes, backslashes, leading `/`, and `..` segments are rejected. Each candidate path is joined onto a canonicalized allowed root, canonicalized to resolve symlinks, verified with `Path::starts_with` against the canonical root, opened, verified via `metadata().is_file()` (rejecting directories, pipes, and special files), and read with a bounded `Read::take`.
- **HTML5-accurate link extraction:** Links are extracted with `html5ever`'s tokenizer in document order, ignoring fake `<link>` tags inside HTML comments, `<script>`, `<style>`, `<textarea>`, `<title>`, `<iframe>`, `<noembed>`, `<noframes>`, and `<xmp>`.

### Resource limits

All limits are enforced before or during reading and parsing:

| Limit | Default | Protects against |
| --- | --- | --- |
| `max_html_bytes` | 2 MiB | Oversized HTML bodies exhausting memory or CPU |
| `max_css_bytes` | 1 MiB | Oversized configured, linked, or per-call CSS (enforced cumulatively with bounded reads) |
| `max_link_tags` | 32 | Documents with excessive `<link rel="stylesheet">` tags |

### Memory safety and fuzzing

- Every published library crate enforces `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, `clippy::unwrap_used = "deny"`, and `clippy::expect_used = "deny"`.
- Two libFuzzer targets (`inline_html` and `link_href`) exercise untrusted HTML, CSS, and stylesheet `href` inputs against tight bounds and a directory-escape canary. See the [threat model](../design/threat-model.md) and [fuzzing notes](../design/fuzzing.md).

## What your application must still do

- **Sanitize untrusted HTML:** CSS inlining parses and serializes HTML, but it is not an XSS sanitizer. If your email templates interpolate untrusted HTML from users (not plain escaped text), sanitize that HTML before or after inlining.
- **Keep `allowed_link_dirs` narrow:** Point `allowed_link_dirs` only at a dedicated directory containing public email CSS assets, never at your repository root or `/`.
- **Harden custom `StylesheetLoader` implementations:** If you install a custom `StylesheetLoader` that reads from storage or the network, enforce your own host allowlist, scheme restrictions, redirect policy, and timeouts.

## Reporting a vulnerability

See [SECURITY.md](../SECURITY.md) for private vulnerability reporting and supported release lines.
