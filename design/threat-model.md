# Threat model: `laravel-rust-mail-css-inliner`

## Scope and trust boundaries

`laravel-rust-mail-css-inliner` parses HTML email bodies and CSS stylesheets and writes inlined CSS declarations into HTML `style` attributes.

### Trusted inputs
- Application configuration (`MailCssInlinerConfig`, `CssInlinerBuilder`), including explicitly configured `css_files` paths and explicitly configured `allowed_link_dirs` directories.
- Application templates and static stylesheets stored under operator-controlled directories.

### Untrusted or semi-trusted inputs
- Rendered HTML email bodies, which may interpolate user-supplied strings (names, comments, messages, markdown output, or third-party HTML snippets).
- `<link rel="stylesheet" href="...">` attributes embedded in HTML bodies.
- `<style>` blocks embedded in HTML bodies.

## Threats and mitigations

### 1. Local file disclosure via `<link rel="stylesheet" href="...">`
- **Risk:** Untrusted markup in an email body could inject `<link rel="stylesheet" href="/etc/passwd">` or path-traversal sequences (`../../secret.env`) to cause the inliner to read files outside intended stylesheet directories.
- **Mitigation:**
  - `css-inline` is compiled with `default-features = false` (neither its `file` nor `http` feature is enabled), eliminating ambient filesystem and network access in the underlying engine.
  - Configured `css_files` are opened nonblocking (`O_NONBLOCK` on Unix), verified via `metadata().is_file()` on the opened descriptor, and read up to `max_css_bytes`.
  - `<link rel="stylesheet" href="...">` resolution is disabled by default (`allowed_link_dirs` is empty).
  - When `allowed_link_dirs` is configured, each directory is opened once at build time as a held `cap_std::fs::Dir` handle. Every `href` is validated before opening (rejecting control characters, empty strings, URI schemes, NUL bytes, backslashes, colons, leading `/`, and `..` segments), opened relative to the held directory FD (`openat2(RESOLVE_BENEATH)` on Linux when available, with confined fallback on older kernels and other platforms) with `O_NONBLOCK` on Unix, verified via `metadata().is_file()` on the opened descriptor, and read up to the remaining `max_css_bytes` budget. Keep allowed directories owned and writable only by trusted operators.

### 2. Server-side request forgery (SSRF) via remote stylesheets
- **Risk:** `<link rel="stylesheet" href="https://...">` or protocol-relative `href="//..."` could trigger outbound HTTP requests to internal services or metadata endpoints.
- **Mitigation:**
  - Outbound HTTP fetching is completely absent from the core crate (no HTTP client dependency; `css-inline` `http` feature disabled).
  - Remote URLs (`http://`, `https://`, `//`, `file://`, `data:`, etc.) are rejected by default with a typed error. Callers requiring external stylesheets must explicitly supply a custom `StylesheetLoader` and enforce their own URL allowlist and timeouts.

### 3. Denial of service (memory and CPU exhaustion)
- **Risk:** Oversized HTML bodies, huge stylesheets, or excessive `<link>` tags could exhaust memory or CPU during email rendering or queued mail delivery.
- **Mitigation:**
  - Configurable hard limits enforced before or during expensive work:
    - `max_html_bytes` (default 2 MiB) checked before parsing HTML.
    - Linear `O(n)` pre-scan rejecting `max_elements` (default 10,000) and `max_attributes_per_tag` (default 128) before `html5ever` runs.
    - Iterative HTML tree traversal enforcing `max_nesting_depth` (default 128) before `css-inline`'s recursive serializer runs.
    - `max_css_bytes` (default 1 MiB, including separator newlines) enforced cumulatively with bounded reads (`Read::take`).
    - `max_css_rules` (default 2,000) and `max_css_declarations` (default 10,000) enforced during CSS pre-validation before selector matching.
    - `max_output_bytes` (default 4 MiB) enforced via a streaming `BoundedWriter` passed to `css_inline::CSSInliner::inline_to`.
    - `max_link_tags` (default 32) limiting `<link rel="stylesheet">` tags per document.
  - Fuzz targets exercise HTML parsing, `<link>` extraction, path containment validation, and CSS inlining on arbitrary byte inputs.

### 4. HTML attribute injection / XSS via CSS inlining
- **Risk:** CSS property names containing decoded CSS escapes (such as `\22` -> `"`) or malformed CSS could break out of double-quoted `style="..."` attributes during serialization and inject arbitrary HTML attributes.
- **Mitigation:**
  - Every CSS declaration across `<style>` blocks (HTML and SVG), configured CSS files, `<link>` stylesheets, extra CSS, and existing inline `style` attributes is validated with `cssparser` before inlining; unsafe decoded property names fail closed with `Error::UnsafeCssPropertyName`.
  - After serialization, the output HTML is reparsed with `html5ever` to verify that inlining never introduced any HTML attribute other than `style`.
  - This crate does not sanitize untrusted HTML against pre-existing XSS (for example `<script>` tags or event handler attributes already in the input HTML). Applications interpolating untrusted HTML into emails must sanitize it before or after inlining.

### 5. Information disclosure in errors and logs
- **Risk:** Error messages or `Debug` output could leak filesystem paths or email content into logs.
- **Mitigation:**
  - Typed `#[non_exhaustive]` errors report high-level causes without dumping email bodies or stylesheet contents.
  - Synthetic addresses (`@example.test`) are used throughout all tests, fixtures, and documentation.
