//! Passes the build settings in `.env` on to the code (see `.env.example`), and embeds the
//! icon and the version information (product name, version, copyright) into the Windows
//! executable, so Explorer shows them and code signing can check them.

/// The settings `.env` may hold. A variable set in the environment wins over the file.
const FROM_DOT_ENV: &[&str] = &["GROOVE_SPOTIFY_CLIENT_ID", "GROOVE_TIDAL_CLIENT_ID"];

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=assets/favicon.ico");
    dot_env();

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return Ok(());
    }

    // FileVersion and ProductVersion come from the version in Cargo.toml.
    winresource::WindowsResource::new()
        .set_icon("assets/favicon.ico")
        .set("ProductName", "Groove Pomodoro")
        .set("FileDescription", "Groove Pomodoro")
        .set("InternalName", "groove-pomodoro")
        .set("OriginalFilename", "groove-pomodoro.exe")
        .set(
            "LegalCopyright",
            "Copyright (c) 2026 Guillermo Bernal. MIT OR Apache-2.0.",
        )
        .compile()
}

/// Reads `KEY=value` lines from `.env`, if there's one, for the code's `option_env!`.
fn dot_env() {
    for key in FROM_DOT_ENV {
        println!("cargo:rerun-if-env-changed={key}");
    }
    // Only an existing file can be watched: one made after the first build needs a
    // `cargo clean -p groove_pomodoro` to be read.
    let Ok(text) = std::fs::read_to_string(".env") else {
        return;
    };
    println!("cargo:rerun-if-changed=.env");
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim().trim_start_matches("export ").trim();
        let value = value.trim().trim_matches('"').trim_matches('\'');
        if FROM_DOT_ENV.contains(&key) && !value.is_empty() && std::env::var_os(key).is_none() {
            println!("cargo:rustc-env={key}={value}");
        }
    }
}
