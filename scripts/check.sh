#!/usr/bin/env bash
# Runs the same checks as CI. Usage: ./scripts/check.sh
set -eux
cd "$(dirname "$0")/.."

bash scripts/fetch_fonts.sh

cargo fmt --all -- --check
cargo clippy --quiet --workspace --all-targets --all-features -- -D warnings
cargo clippy --quiet --workspace --lib --target wasm32-unknown-unknown -- -D warnings
cargo test --quiet --workspace --all-targets --all-features
trunk build
