## What this changes

<!-- What and why, in a few sentences. Link the issue it closes, if any. -->

## How it was tested

- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` and `cargo clippy --workspace -- -D warnings`
- [ ] `cargo test --workspace`
- [ ] `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --document-private-items` (if docs or item visibility changed)
- [ ] Relevant script/i18n checks (`npm run test:signing`, `test:store`, `test:i18n`, `test:bench`, `test:plugins`, `node scripts/i18n.mjs status`)
- [ ] Tried it in the app with `cargo run -p glint` (and `powershell -STA -File tests\e2e\run.ps1`, for changes to what the window does)

## Screenshots

<!-- For UI changes: before and after, or a short GIF. -->
