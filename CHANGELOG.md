# Changelog

All notable changes to this package. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow the package standards'
versioning rules: while the version is `0.x`, a minor release may break, a patch never does.

## [Unreleased]

## [0.5.0] - 2026-12-27

Requires `laravel-rust` 0.7 (was 0.5).

### Changed

- **Breaking:** requires `laravel-rust` 0.7 (was 0.5).

### Migration from 0.4

Update your dependencies in `Cargo.toml`.

Before:

```toml
[dependencies]
laravel-rust = "0.5"
laravel-rust-mail-css-inliner = "0.4"
```

After:

```toml
[dependencies]
laravel-rust = "0.7"
laravel-rust-mail-css-inliner = "0.5"
```

If you use only `laravel-rust-mail-css-inliner-core`, update it to `"0.5"`. The core crate remains independent of Laravel.

## [0.4.0] - 2026-12-22

Requires `laravel-rust` 0.5 (was 0.4).

### Changed

- **Breaking:** requires `laravel-rust` 0.5 (was 0.4).

### Added

- A Discord community badge, a "Questions and help" contact in the issue chooser and `SUPPORT.md`.

### Fixed

- The guides, the crate docs and `parity.toml` name the framework version this release requires.

### Migration from 0.3

Update your dependencies in `Cargo.toml`.

Before:

```toml
[dependencies]
laravel-rust = "0.4"
laravel-rust-mail-css-inliner = "0.3"
```

After:

```toml
[dependencies]
laravel-rust = "0.5"
laravel-rust-mail-css-inliner = "0.4"
```

If you use only `laravel-rust-mail-css-inliner-core`, update it to `"0.4"`. The core crate remains independent of Laravel.

## [0.3.0] - 2026-12-17

Requires `laravel-rust` 0.4 (was 0.3).

### Changed

- **Breaking:** requires `laravel-rust` 0.4 (was 0.3).

### Migration from 0.2

Update your dependencies in `Cargo.toml`.

Before:

```toml
[dependencies]
laravel-rust = "0.3"
laravel-rust-mail-css-inliner = "0.2"
```

After:

```toml
[dependencies]
laravel-rust = "0.4"
laravel-rust-mail-css-inliner = "0.3"
```

If you use only `laravel-rust-mail-css-inliner-core`, update it to `"0.3"`. The core crate remains independent of Laravel.

## [0.2.1] - 2026-12-13

### Fixed

- Update install snippets in `README.md`, `docs/home.toml`, and `docs/getting-started.md` to target the `0.2` release line.

## [0.2.0] - 2026-12-13

### Changed

- **Breaking:** Reject Windows reserved device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1`–`COM9`, `LPT1`–`LPT9`, and superscript-digit `COM¹`/`²`/`³` and `LPT¹`/`²`/`³`, case-insensitively and including extension or trailing-dot/space variants) in every local stylesheet path component across all platforms. Files such as `con.css` in an allowed directory on Linux/macOS are now rejected with `Error::DisallowedStylesheetPath`.
- **Breaking:** Classify single-letter Windows drive-qualified and drive-relative stylesheet paths (such as `C:\styles.css` or `C:foo.css`) as `Error::DisallowedStylesheetPath` instead of `Error::RemoteStylesheetDisabled`, while preserving `Error::RemoteStylesheetDisabled` for remote and multi-letter URI schemes (`http:`, `https:`, `file:`, `data:`, `javascript:`).

### Migration from 0.1.x

- Rename any local stylesheet or parent directory whose stem is a Windows device name:

  ```html
  <!-- Before (0.1.x on Unix) -->
  <link rel="stylesheet" href="con.css">

  <!-- After (0.2.0) -->
  <link rel="stylesheet" href="contact.css">
  ```

- If your application matches error variants for Windows drive-prefixed stylesheet links (`C:\...`, `C:foo.css`), match `Error::DisallowedStylesheetPath` instead of `Error::RemoteStylesheetDisabled`:

  ```rust
  // Before (0.1.x)
  match inliner.inline_html(html) {
      Err(Error::RemoteStylesheetDisabled { .. }) => { /* matched C:foo.css */ }
      _ => {}
  }

  // After (0.2.0)
  match inliner.inline_html(html) {
      Err(Error::DisallowedStylesheetPath { .. }) => { /* matches C:foo.css and C:\styles.css */ }
      Err(Error::RemoteStylesheetDisabled { .. }) => { /* matches http:, https:, file:, data:, etc. */ }
      _ => {}
  }
  ```

## [0.1.0] - 2026-12-12

Requires `laravel-rust` 0.3 and Rust 1.99.

### Added

- Framework-free core crate `laravel-rust-mail-css-inliner-core` built on `css-inline` 0.27 (`default-features = false`) with `CssInliner`, `CssInlinerBuilder`, `InlinerOptions`, `LinkPolicy`, `StylesheetLoader`, and typed `#[non_exhaustive]` `Error`.
- Security controls: held-directory capability containment (`cap_std::fs::Dir`) and nonblocking regular-file opens for configured and linked stylesheets, disabled remote stylesheet fetching by default, CSS property-name validation and post-inlining HTML attribute verification, and configurable bounds for HTML size, output size, cumulative CSS size, link count, nesting depth, element count, tag attribute count, and CSS rules/declarations.
- Laravel for Rust 0.3 adapter crate `laravel-rust-mail-css-inliner` with `MailCssInlinerConfig`, `MailCssInlinerServiceProvider`, `MailCssInliner`, `Inlined<M>`, `MailableExt::inlined()`, and `testing::fake()` / `testing::restore()` / standalone test helpers.
- 41 deterministic PHP 8.5 conformance fixtures from `fedeisas/laravel-mail-css-inliner` 6.0.0 (`level = full`: 25 covered, 13 diverged, 0 planned), libFuzzer targets (`inline_html`, `link_href`), and complete user documentation under `docs/`.
