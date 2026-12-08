# Contributing to Groove Pomodoro

Thanks for wanting to help! Bug reports, ideas, translations and code are all welcome.

## Reporting bugs and ideas

Open an [issue](https://github.com/guilleixy/groove-pomodoro/issues). For bugs, include your OS, the app version and the steps to reproduce it.

## Development setup

1. Install [Rust](https://rustup.rs/). The toolchain version is pinned in `rust-toolchain.toml` and installs itself.
   - **Windows:** also install the Visual Studio Build Tools (*Desktop development with C++*), and build from PowerShell or cmd rather than Git Bash.
   - **Linux:** `sudo apt-get install libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev libssl-dev libasound2-dev`
2. Run the app: `cargo run`

## Before opening a pull request

Run the same checks as CI:

```sh
cargo fmt --all
cargo clippy --all-targets -- -D warnings
cargo test
```

or everything at once (needs [Trunk](https://trunkrs.dev/) for the web build): `bash scripts/check.sh`

- Keep pull requests focused on one change, and describe what and why.
- Add tests for logic (see `src/domain/`).
- The lints in `Cargo.toml` are strict on purpose. If one gets in the way, prefer `#[expect(lint, reason = "...")]` over `allow`.

## Common changes

- **Add a language:** in `src/ui/i18n.rs`, add a variant to `Lang`, a `Texts` constant with the translations, and list it in `Lang::ALL`, `Lang::name` and `Lang::texts`.
- **Add a color theme:** in `src/ui/theme.rs`, add a variant to `Theme`, its colors in `Theme::scheme`, list it in `Theme::ALL`, and add its name to `themes` in every language in `src/ui/i18n.rs`.
- **Add a music service with accounts:** in `src/services/`, a module whose account implements `Account` (and `Remote`, if the service can play records on the user's devices), then its variant in `Service` (`src/services/account.rs`) with its arms in the `match`es there, and its hint in `Texts::service_hint`.
- **Change the icon:** edit `examples/make_icon.rs` and run `cargo run --example make_icon`; it rewrites the icons in `assets/`.

## Releases

Maintainers: update the version in `Cargo.toml` and `CHANGELOG.md`, then push a tag:

```sh
git tag v0.1.0
git push origin v0.1.0
```

The `Release` workflow builds Windows, macOS and Linux archives and publishes a GitHub release.

## License

By contributing, you agree that your contributions are dual licensed under MIT and Apache-2.0, like the rest of the project.
