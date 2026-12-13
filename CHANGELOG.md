# Changelog

All notable changes to this package. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow the package standards'
versioning rules: while the version is `0.x`, a minor release may break, a patch never does.

## [Unreleased]

## [0.1.1] - 2026-12-13

### Fixed

- Enforce portable local stylesheet paths by rejecting Windows device names in every component, including names with extensions or superscript digits, on all platforms.
- Classify Windows drive-qualified stylesheet paths as `DisallowedStylesheetPath` and keep `RemoteStylesheetDisabled` for remote and scheme-qualified URLs.

## [0.1.0] - 2026-12-12

Requires `laravel-rust` 0.3 and Rust 1.99.

### Added

- Framework-free core crate `laravel-rust-mail-css-inliner-core` built on `css-inline` 0.27 (`default-features = false`) with `CssInliner`, `CssInlinerBuilder`, `InlinerOptions`, `LinkPolicy`, `StylesheetLoader`, and typed `#[non_exhaustive]` `Error`.
- Security controls: held-directory capability containment (`cap_std::fs::Dir`) and nonblocking regular-file opens for configured and linked stylesheets, disabled remote stylesheet fetching by default, CSS property-name validation and post-inlining HTML attribute verification, and configurable bounds for HTML size, output size, cumulative CSS size, link count, nesting depth, element count, tag attribute count, and CSS rules/declarations.
- Laravel for Rust 0.3 adapter crate `laravel-rust-mail-css-inliner` with `MailCssInlinerConfig`, `MailCssInlinerServiceProvider`, `MailCssInliner`, `Inlined<M>`, `MailableExt::inlined()`, and `testing::fake()` / `testing::restore()` / standalone test helpers.
- 41 deterministic PHP 8.5 conformance fixtures from `fedeisas/laravel-mail-css-inliner` 6.0.0 (`level = full`: 25 covered, 13 diverged, 0 planned), libFuzzer targets (`inline_html`, `link_href`), and complete user documentation under `docs/`.
