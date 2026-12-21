# Development

Use Rust 1.98 or later, Python 3.11+ for packaging and a native C toolchain with CMake. Cargo.lock pins the official CreateOS SDK to c8b04632. The published 0.1.1 crate requires a yanked Serde version.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
./package.sh
cargo test --locked --test package -- --ignored
```

The SDK tests bind loopback ports and use dummy credentials. The package test installs the release archive into a temporary MagicMtn registry and checks credential-free discovery. Build on the target platform. The packaging script assumes Cargo's default target directory.

The provider is a Rust binary. The embedded Python runner executes inside the VM, so changes to src/runner.py require a rebuild. Keep command arguments literal, drain both pipes, and test the guest user, exit status, timeout and output limits when changing execution.

For live validation, use an authorized development account and the README walkthrough. Check the session labels in CreateOS after both success and failure. Never retry an ambiguous create or command automatically. A local lock and label lookup guard against repeat creates within a provider process. Concurrent hosts still require server-side uniqueness for a strict guarantee.
