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
- **Remote URLs blocked by default:** `http://`, `https://`, protocol-relative `//`, `file://`, `data:`, and other URI schemes are rejected with `Error::RemoteStylesheetDisabled`. A single ASCII letter followed by a colon is treated as a Windows drive prefix and returns `Error::DisallowedStylesheetPath`.
- **Held-directory containment and nonblocking opens:** Each configured `allowed_link_dir` is opened once at build time as a capability directory (`cap_std::fs::Dir`). Every `<link>` `href` is checked before filesystem access: control characters, empty strings, NUL bytes, backslashes, colons, leading `/`, and `..` segments are rejected. Opening executes directly against the held directory descriptor (`openat2(RESOLVE_BENEATH)` on Linux when available, falling back to component-by-component confined resolution on older kernels and other platforms) with `O_NONBLOCK` on Unix, then checks `metadata().is_file()` on the opened descriptor before bounded reading. Configured `css_files` also use nonblocking opens and regular-file checks so FIFOs never stall startup or mail delivery.
- The built-in link loader rejects Windows device names in every path component on all platforms. The check is case-insensitive and covers `CON`, `PRN`, `AUX`, `NUL`, `COM1` through `COM9`, and `LPT1` through `LPT9`, including the superscript digits `¹`, `²`, and `³` for `COM` and `LPT`. Extensions and spaces before an extension do not make a device name valid.
- **Tree-aligned link and style inspection:** Links, `<style>` blocks (HTML and SVG), and inline `style` attributes are inspected using `html5ever::parse_document` with an iterative traversal matching the engine's tree construction and `data-css-inline="ignore"` rules.

### CSS property-name validation and post-inlining attribute verification

- Every CSS declaration across `<style>` blocks, configured CSS files, `<link>` stylesheets, per-call CSS, and existing inline `style` attributes is parsed with `cssparser` before inlining; decoded property names containing `"`, `'`, `<`, `>`, `&`, `=`, `;`, `:`, `\`, `/`, backticks, whitespace, or control characters fail closed with `Error::UnsafeCssPropertyName`.
- After serialization, the output HTML is reparsed with `html5ever` to verify that inlining never introduced any HTML attribute other than `style`.

### Resource limits

All limits are enforced before or during reading, parsing, and streaming serialization:

| Limit | Default | Protects against |
| --- | --- | --- |
| `max_html_bytes` | 2 MiB | Oversized HTML bodies |
| `max_output_bytes` | 4 MiB | Style-expansion output amplification (enforced during streaming serialization) |
| `max_css_bytes` | 1 MiB | Oversized configured, linked, or per-call CSS (cumulative, including newline separators) |
| `max_link_tags` | 32 | Documents with excessive `<link rel="stylesheet">` tags |
| `max_nesting_depth` | 128 | Deeply nested HTML exhausting serializer call stack |
| `max_elements` | 10,000 | Excessive DOM element counts |
| `max_attributes_per_tag` | 128 | Quadratic attribute scanning in HTML tokenization |
| `max_css_rules` | 2,000 | Excessive selector-matching work |
| `max_css_declarations` | 10,000 | Excessive declaration processing and style-map growth |

### Memory safety and fuzzing

- Every published library crate enforces `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, `clippy::unwrap_used = "deny"`, and `clippy::expect_used = "deny"`.
- Two libFuzzer targets (`inline_html` and `link_href`) exercise untrusted HTML, CSS, and stylesheet `href` inputs against tight bounds and a directory-escape canary. See the [threat model](../design/threat-model.md) and [fuzzing notes](../design/fuzzing.md).

## What your application must still do

- **Sanitize untrusted HTML:** CSS inlining parses and serializes HTML, but it is not an XSS sanitizer. If your email templates interpolate untrusted HTML from users (not plain escaped text), sanitize that HTML before or after inlining.
- **Keep `allowed_link_dirs` narrow:** Point `allowed_link_dirs` only at a dedicated directory containing public email CSS assets, never at your repository root or `/`.
- **Harden custom `StylesheetLoader` implementations:** If you install a custom `StylesheetLoader` that reads from storage or the network, enforce your own host allowlist, scheme restrictions, redirect policy, and timeouts.

## Reporting a vulnerability

See [SECURITY.md](../SECURITY.md) for private vulnerability reporting and supported release lines.
