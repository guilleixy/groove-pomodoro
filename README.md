# Groove Pomodoro

[![CI](https://github.com/guilleixy/groove-pomodoro/actions/workflows/rust.yml/badge.svg)](https://github.com/guilleixy/groove-pomodoro/actions/workflows/rust.yml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)

**A pomodoro timer that measures focus in albums.** Pick a record, press play, and work while it spins: the album is split into focus blocks, with breaks in between, and you can see which song should be playing at every moment.

[Leer en español](README.es.md)

<p align="center"><img src="docs/demo.gif" width="360" alt="Groove Pomodoro: searching for an album, picking it and starting the timer while the record spins"></p>

## Features

- **Album-length focus.** Search any album (via the public Deezer API), or paste a Deezer, Spotify or TIDAL link to an album or playlist, and the album sets the rhythm: it's split into blocks of about your focus length (a 50 min album with 25 min focus → 2 blocks), cutting at the end of a song so a break never stops one halfway.
- **Follow the groove.** See the song that should be playing, its progress, and the whole album as a bar with a segment per song. Click a song to jump to it.
- **In sync with your player.** The timer and the music player you're using (Spotify, TIDAL, Apple Music, YouTube Music in the browser…) move together, both ways: start or pause the focus and the music starts or pauses, breaks pause it, and clicking a song takes the player there. Pause the music, skip a song or scrub it in the player, and the timer follows. It goes through the system's media controls, so there's no account to connect. "Open in…" finds the album in your service. On macOS only Spotify and Music can be synced (macOS doesn't let apps control other players).
- **Spotify, the rich way.** In the desktop app, connect your Spotify Premium account and the timer plays any album or playlist from the exact song and second, on any device. Your playlists and saved albums show up when picking music, and the "Playing" tab shows your queue.
- **TIDAL playlists.** In the desktop app, connect your TIDAL account and your playlists and saved albums show up when picking music, and pasted TIDAL links open. The TIDAL app follows the timer through the system's media controls (TIDAL's API can't control playback).
- **Groove with what's playing.** One click makes the album or playlist that's playing the timer's record, picking up where the music is.
- **Spinning record.** The album cover turns as a vinyl record behind the clock while you focus (or pick the minimal layout).
- **Dressed like the album.** Three layouts take their colors from the album cover, picking out its own contrasting colors for focus, breaks and text (and making up any it lacks):
  - **Chameleon:** the whole theme, with the record.
  - **Mosaic:** the cover as flat tiles of its own colors behind the clock.
  - **Cover:** the cover itself behind the clock.

  The text always keeps enough contrast to read, and colors fade smoothly when the album or the phase changes.
- **Classic pomodoro too.** Configurable focus, short and long breaks, rounds, and auto-start. Without an album it works as a regular pomodoro timer.
- **Timer outside the window.** In the macOS menu bar, or as an icon with the minutes left in the Windows notification area.
- **Themes and languages.** Six color themes (Sunset, Ocean, Forest, Bubblegum, Night, Mono), and six languages: English, Spanish, French, German, Italian and Portuguese (the system's, if it's one of them).
- **Small and frameless.** A custom title bar, resizable down to a tiny window that only shows what fits.

## Download

Get the latest version from the [Releases](https://github.com/guilleixy/groove-pomodoro/releases) page.

- **macOS** (Apple Silicon and Intel): download `…-macos-universal.zip`, unzip it and drag **Groove Pomodoro.app** to *Applications*.
  The app isn't signed with an Apple developer account, so the first time macOS blocks it. Allow it once:
  1. Open the app; macOS says it can't verify the developer. Close the message.
  2. Go to *System Settings → Privacy & Security*, scroll down and click **Open Anyway** next to Groove Pomodoro.

  Or from the Terminal: `xattr -dr com.apple.quarantine "/Applications/Groove Pomodoro.app"`
- **Windows:** download `…-windows-msvc.zip`, unzip it and run `groove-pomodoro.exe`. SmartScreen may warn about an unknown publisher: *More info → Run anyway*.
- **Linux:** download `…-linux-gnu.tar.gz`, extract it and run `groove-pomodoro`.

## Build from source

You need [Rust](https://rustup.rs/) (the version is pinned in `rust-toolchain.toml` and installed automatically).

- **Windows:** the [Visual Studio Build Tools](https://visualstudio.microsoft.com/downloads/) with the *Desktop development with C++* workload. Build from PowerShell or cmd: Git Bash ships a different `link.exe` that breaks the build.
- **Linux:** `sudo apt-get install libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev libssl-dev libasound2-dev`

```sh
git clone https://github.com/guilleixy/groove-pomodoro.git
cd groove-pomodoro
cargo run --release
```

### Spotify

Spotify shows up in the settings only in builds with a Client ID from a Spotify app (Spotify's Web API doesn't have keys shared by everyone):

1. Log in at <https://developer.spotify.com/dashboard> with an account that has **Premium** and click **Create app**.
2. Add `http://127.0.0.1:43117/callback` as a **Redirect URI** (exactly so: Spotify doesn't take `localhost`), tick **Web API**, and save.
3. Copy the app's **Client ID** and build the app with it: copy `.env.example` to `.env` (git ignores it) and set `GROOVE_SPOTIFY_CLIENT_ID` there, or set that environment variable. The release workflow takes it from the repository variable of the same name.
4. While the Spotify app is in *Development mode*, only the accounts you add in its **User Management** (up to five) can log in.

### TIDAL

Likewise, TIDAL shows up in the settings only in builds with a Client ID from a TIDAL app:

1. Log in at <https://developer.tidal.com/dashboard> and create an app.
2. Add `http://127.0.0.1:43117/callback` as its **Redirect URI**, and give it the scopes `user.read`, `collection.read` and `playlists.read`.
3. Set its **Client ID** as `GROOVE_TIDAL_CLIENT_ID` in `.env` (or in the environment, or in the repository variable of the same name for releases).

The Client IDs aren't secret: the app logs in with PKCE, which needs no client secret. Spotify and TIDAL only work in the desktop app (they log in through a local address).

### Web version

Try it in the browser at **<https://guilleixy.github.io/groove-pomodoro/>**, or run it locally with [Trunk](https://trunkrs.dev/): `trunk serve`.

The Deezer API doesn't allow regular requests from other websites (no CORS headers), so the web version asks for its data with JSONP instead. The taskbar timer is desktop-only.

## Usage

| | |
|---|---|
| <kbd>Space</kbd> | Start / pause |
| <kbd>Esc</kbd> | Back to the timer |
| ♫ | Pick an album or playlist, or groove with what's playing |
| ⚙ | Settings: durations, layout, theme, language, taskbar timer |
| ↺ / ⏭ | Restart the phase / skip to the next one |

Drag the top row to move the window, double-click it to maximize, and drag the edges to resize.

## Project structure

```
src/
├── main.rs              Entry point (native and web)
├── domain/              What the app is about, with no UI, service or platform
│   ├── pomodoro.rs      Timer state machine (phases, rounds, album blocks)
│   ├── record.rs        Albums, playlists and their songs; splitting an album in blocks
│   ├── links.rs         Pasted links to records, and links to open them in each service
│   ├── playback.rs      A music player as the app sees it: what it plays, what it's told
│   └── sync.rs          Keeping the player and the timer in step, both ways
├── services/            Music services over the network
│   ├── task.rs          Requests in flight, polled every frame
│   ├── http.rs          GETs on the desktop and on the web (JSONP)
│   ├── deezer.rs        Deezer API: album search, albums and playlists
│   ├── account.rs       The services with accounts, and the Account port they implement
│   ├── oauth.rs         Logging in to a service in the browser (PKCE, local address)
│   ├── spotify.rs       Spotify Web API: login, library, playback and queue
│   └── tidal.rs         TIDAL API: login, library, albums and playlists
├── platform/            The computer the app runs on
│   ├── player/          The music players on this computer (Windows SMTC, Linux MPRIS, macOS scripts)
│   ├── sound.rs         The chimes, synthesized and played
│   └── tray.rs          Menu bar / notification area timer
└── ui/                  The user interface
    ├── app/             The app state and its screens
    │   ├── mod.rs       Frame loop, requests, window title and tray
    │   ├── header.rs    Top row / custom title bar, window resizing
    │   ├── colors.rs    The colors on screen, fading between theme, cover and phase
    │   ├── player_sync.rs  Keeping the music player and the timer in step
    │   ├── timer_page.rs  Clock, controls, now playing, spinning record
    │   ├── album_page.rs  Picking music: search, your library, what's playing
    │   ├── records.rs   Loading records from Deezer, links, the connected services or the player
    │   └── settings_page.rs
    ├── widgets/         Custom-painted widgets and the settings form
    ├── chameleon.rs     Colors from the album cover (Chameleon, Mosaic and Cover layouts)
    ├── theme.rs         Fonts and color themes
    ├── i18n.rs          Translations
    └── prefs.rs         Saved preferences (language, theme, layout…)
examples/make_icon.rs  Draws the app icon (cargo run --example make_icon)
scripts/               check.sh (runs the CI checks locally),
                       bundle_macos.sh (makes the macOS .app), package_msix.ps1 (Microsoft Store)
packaging/windows/     Microsoft Store manifest and logos (see its README)
assets/                Icons, fonts and web files
```

## Contributing

Contributions are welcome: bug reports, ideas, translations and code. See [CONTRIBUTING.md](CONTRIBUTING.md).

## Credits

- Album data from the [Deezer API](https://developers.deezer.com/), and from the [Spotify Web API](https://developer.spotify.com/documentation/web-api) and the [TIDAL API](https://developer.tidal.com/) when connected. This project isn't affiliated with Deezer, Spotify or TIDAL.
- Built with [egui and eframe](https://github.com/emilk/egui), starting from [eframe_template](https://github.com/emilk/eframe_template).
- Fonts: [Krona One](https://fonts.google.com/specimen/Krona+One) by Sorkin Type and [Outfit](https://github.com/Outfitio/Outfit-Fonts) by the Outfit Project Authors, both under the [SIL Open Font License](assets/fonts/).
- Color palette from [Color Hunt](https://colorhunt.co/palette/fba17ef7d794ff9a00ee6200).

## Privacy

Groove Pomodoro doesn't collect any data. Searches go to the Deezer API, and, if you connect them, Spotify and TIDAL calls go straight to them. See [PRIVACY.md](PRIVACY.md).

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option. The fonts in `assets/fonts/` keep their own license, the SIL Open Font License 1.1.
