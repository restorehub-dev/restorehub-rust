# Contributing

1. Endpoints, models and the per-operation test are generated. To pick up API changes,
   replace `spec/openapi.json` with `https://api.restorehub.net/api/v1/openapi.json` and run
   `python3 scripts/generate.py` (stdlib only; runs rustfmt). Never hand-edit
   `src/api.rs`, `src/models.rs` or `tests/all_operations.rs`.
2. Run `cargo fmt --check`, `cargo clippy --all-features --all-targets -- -D warnings`
   and `cargo test --all-features` before opening a pull request.
3. Add an entry to `CHANGELOG.md`.

Report security issues privately, see `SECURITY.md`.
