# laravel-rust-mail-css-inliner

Rust port of [`fedeisas/laravel-mail-css-inliner`](https://github.com/fedeisas/laravel-mail-css-inliner): inline CSS from style blocks and stylesheets into HTML emails for Laravel for Rust.

The package parses `<style>` blocks, configured CSS files, and opt-in allowlisted `<link rel="stylesheet">` tags, then writes matching declarations into HTML `style` attributes while keeping `@media` rules intact. Use the adapter with Laravel for Rust 0.4, or use `laravel-rust-mail-css-inliner-core` directly without a framework.

| If you want to... | Read |
| --- | --- |
| Install the package and inline your first email | [Getting started](getting-started.md) |
| Configure CSS files, allowed link directories, and size limits | [Configuration](configuration.md) |
| Follow end-to-end recipes for mailables, links, views, and core usage | [Cookbook](cookbook.md) |
| Record and assert inlined emails in application tests | [Testing](testing.md) |
| Map PHP calls, config keys, and differences to Rust | [Migrating from PHP](migrating-from-php.md) |
| Diagnose configuration, path, size, or cascade issues | [Troubleshooting](troubleshooting.md) |
| Review trust boundaries, link containment, and resource bounds | [Security](security.md) |

Community package, not affiliated with Laravel.
