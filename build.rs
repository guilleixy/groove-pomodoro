//! Embeds the icon and the version information (product name, version, copyright) into the
//! Windows executable, so Explorer shows them and code signing can check them.
//! Does nothing when building for other platforms.

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=assets/favicon.ico");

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
