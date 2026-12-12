# Conformance

PHP is the oracle. The pinned PHP project in `php/` runs every case in `cases/` through
`fedeisas/laravel-mail-css-inliner` 6.0.0 (and `tijsverkoyen/css-to-inline-styles` 2.4.0) and writes
the results to `fixtures/`. The Rust tests compare the package's output against those fixtures and
name the case's `id` whenever one differs.

```text
conformance/
├── cases/          inputs: JSON case groups and CSS fixtures under cases/css/
├── php/            pinned Composer project (fedeisas/laravel-mail-css-inliner 6.0.0 + symfony/mailer)
│   └── generate.php  runs every case through CssInlinerPlugin and writes fixtures/
├── fixtures/       PHP's output, generated and committed, with provenance and manifest.json
└── generate.sh     the regeneration command named in parity.toml
```

## Counting rule

**A case is one object with an `"id"` inside `cases[]` in any fixture file except `manifest.json`.**
`parity.toml` records that total in `[fixtures] count`, and `fixtures/manifest.json` repeats it as
`cases`.

Each fixture case carries both its self-contained inputs (`in`, including CSS file contents and linked
stylesheet contents) and PHP's output (`out`, including verbatim HTML, plain text, attachments, and
parsed DOM style facts) so follower ports syncing `conformance/fixtures/` with `kit parity sync` have
every input and expected output in one directory.

## Groups

| File | What PHP runs |
| --- | --- |
| `style-tags.json` | `<style>` blocks, selector specificity, cascade, existing inline styles, `!important`, `@media`, pseudo-classes, UTF-8/entities/comments, empty/fragment/malformed inputs |
| `css-files.json` | Configured `css-files` in single, multi-file, reversed, and combined precedence configurations |
| `link-tags.json` | `<link rel="stylesheet">`, multiple links, non-stylesheet `<link>` preservation, mixed link types, case matching, combined precedence |
| `mail-messages.json` | `CssInlinerPlugin::handle(MessageSending)` and `handleSymfonyEvent(MessageEvent)` across HTML, plain-text, multipart/alternative, attachments, and empty bodies |

## Synthetic data

All email addresses in cases and fixtures are synthetic (`sender@example.test`,
`recipient@example.test`). No network requests are made during generation.
