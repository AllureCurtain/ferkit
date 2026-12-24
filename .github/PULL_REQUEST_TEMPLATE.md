## Summary

<!-- Briefly describe what this PR changes and why. -->

## Related Issue

<!-- Fixes #... -->

## Checklist

- [ ] Code formatted with `cargo fmt --all -- --check`
- [ ] Zero Clippy warnings: `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] Workspace tests pass: `cargo test --workspace`
- [ ] MSRV checked:
  - `cargo +1.89 check -p ferkit-core -p ferkit-cli --all-targets`
  - `cargo +1.100 check -p ferkit-gpui --all-targets` (if `ferkit-gpui` touched)
- [ ] All 5 locales (`en`, `zh-CN`, `zh-TW`, `ja`, `ko`) updated if tools or options were added/renamed
- [ ] Security & offline boundaries verified:
  - No `unsafe` code (`#![forbid(unsafe_code)]`) and no production `.unwrap()`
  - 100% offline execution, no implicit local filesystem path reads from plain-text/MCP inputs
  - Resource limits / cancellation checks enforced on untrusted or large inputs
  - Sensitive options marked `.as_secret()` and never persisted to disk
