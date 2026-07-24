# Contributing

Contributions and real NWWS product samples are welcome. Remove credentials,
account identifiers, and unrelated personal data before adding fixtures.

Before opening a pull request, run:

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
cargo test --no-default-features
```

Parser bug reports should include the product family and a sanitized raw text
sample whenever possible.
