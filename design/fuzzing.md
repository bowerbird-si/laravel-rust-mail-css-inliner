# Fuzzing: `laravel-rust-mail-css-inliner`

Two libFuzzer targets under `fuzz/` exercise the parsers and security boundaries of
`laravel-rust-mail-css-inliner-core` on arbitrary byte inputs:

| Target | Entry point | What it checks |
| --- | --- | --- |
| `inline_html` | `fuzz/fuzz_targets/inline_html.rs` | Arbitrary UTF-8 HTML and extra CSS under both `LinkPolicy::Reject` and `LinkPolicy::Ignore` with bounded limits; must never panic or loop unboundedly. |
| `link_href` | `fuzz/fuzz_targets/link_href.rs` | Arbitrary `<link rel="stylesheet" href="...">` attribute values against a sandbox directory containing a canary file in its parent directory; must never panic and must never disclose the canary in successful output. |

## Running locally

```sh
cargo +nightly fuzz run inline_html -- -max_total_time=30 -max_len=4096
cargo +nightly fuzz run link_href -- -max_total_time=30 -max_len=512
```

## Recorded runs

- **2026-12-12** (`nightly`, ASan, seed corpora in `fuzz/corpus/`):
  - `inline_html`: 22,023 runs in 9s, 0 crashes.
  - `link_href`: 60,654 runs in 9s, 0 crashes, 0 canary disclosures in successful output.
