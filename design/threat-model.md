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
  - Configured `css_files` are loaded only from operator-supplied config paths.
  - `<link rel="stylesheet" href="...">` resolution is disabled by default (`allowed_link_dirs` is empty).
  - When `allowed_link_dirs` is configured, every `href` is validated before opening: URL schemes, null bytes, empty paths, and absolute paths are rejected; the path is joined onto each canonicalized allowed root, canonicalized to resolve symlinks and `..`, verified to remain strictly inside the canonical root, checked to be a regular file, and read up to `max_css_bytes`.

### 2. Server-side request forgery (SSRF) via remote stylesheets
- **Risk:** `<link rel="stylesheet" href="https://...">` or protocol-relative `href="//..."` could trigger outbound HTTP requests to internal services or metadata endpoints.
- **Mitigation:**
  - Outbound HTTP fetching is completely absent from the core crate (no HTTP client dependency; `css-inline` `http` feature disabled).
  - Remote URLs (`http://`, `https://`, `//`, `file://`, `data:`, etc.) are rejected by default with a typed error. Callers requiring external stylesheets must explicitly supply a custom `StylesheetLoader` and enforce their own URL allowlist and timeouts.

### 3. Denial of service (memory and CPU exhaustion)
- **Risk:** Oversized HTML bodies, huge stylesheets, or excessive `<link>` tags could exhaust memory or CPU during email rendering or queued mail delivery.
- **Mitigation:**
  - Configurable hard limits with conservative defaults:
    - `max_html_bytes` (default 2 MiB) checked before parsing HTML.
    - `max_css_bytes` (default 1 MiB) enforced cumulatively across configured files and resolved `<link>` stylesheets using bounded reads (`Read::take`), never reading unbounded files into memory.
    - `max_link_tags` (default 32) limiting the number of `<link rel="stylesheet">` tags processed per document.
  - Fuzz targets exercise HTML parsing, `<link>` extraction, path containment validation, and CSS inlining on arbitrary byte inputs to ensure no panics or unbounded loops.

### 4. HTML injection / XSS in email markup
- **Risk:** CSS inlining rewrites HTML and `style` attributes; malformed CSS or HTML could break out of attribute quotes or alter markup semantics.
- **Mitigation:**
  - HTML parsing and serialization rely on html5ever / `css-inline` (spec-compliant HTML5 parser and serializer that escapes attribute values).
  - This crate does not sanitize untrusted HTML against XSS (for example `<script>` tags or event handler attributes). Applications interpolating untrusted HTML into emails must sanitize it before or after inlining.

### 5. Information disclosure in errors and logs
- **Risk:** Error messages or `Debug` output could leak filesystem paths or email content into logs.
- **Mitigation:**
  - Typed `#[non_exhaustive]` errors report high-level causes without dumping email bodies or stylesheet contents.
  - Synthetic addresses (`@example.test`) are used throughout all tests, fixtures, and documentation.
