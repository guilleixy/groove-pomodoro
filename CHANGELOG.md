# Changelog

All notable changes to this project are documented here.
The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- A chime when each phase ends: a bright one when focus is over and a calm one when the break is. Five sounds to pick from in Settings → Tone (Bell, Bowl, Marimba, Glass and Retro); picking one plays it. The chimes are synthesized by the app, so no audio files are bundled. They can be turned off, and their volume set, in Settings → Sound. Building on Linux now needs `libasound2-dev`.

### Changed

- Mosaic and Cover: while focusing (the album plays), the colors over the cover follow its tone, so a dark cover stays dark. In breaks they take the opposite tone, which sets the break apart. Before, a dark cover could turn light while focusing and dark in breaks.
- The settings fit narrow windows: below a certain width each label goes above its options, and the options wrap instead of overlapping.
- The window can be made smaller (down to 220×190). In a very short window the timer shows only the clock and its controls, and a header title that doesn't fit is cut short.
- Player sync reacts at once on Windows and Linux: players report their changes (play, pause, song, position) and the app no longer waits for its next check. On macOS it still checks every second.
- Player sync follows the player that plays the chosen album, even when another one (a video in the browser) is the system's current player or is playing too. Commands go to that player.

### Fixed

- Mosaic and Cover: the buttons, fields and selected options in the settings and album screens were filled in nearly the same color as their text, which made them unreadable. Fills now always leave the text readable (WCAG AA), and faded text never drops below that contrast.

### Added

- A chime when each phase ends: a bright one when focus is over and a calm one when the break is. Five sounds to pick from in Settings → Tone (Bell, Bowl, Marimba, Glass and Retro); picking one plays it. The chimes are synthesized by the app, so no audio files are bundled. They can be turned off, and their volume set, in Settings → Sound. Building on Linux now needs `libasound2-dev`.

### Changed

- Mosaic and Cover: while focusing (the album plays), the colors over the cover follow its tone, so a dark cover stays dark. In breaks they take the opposite tone, which sets the break apart. Before, a dark cover could turn light while focusing and dark in breaks.
- The settings fit narrow windows: below a certain width each label goes above its options, and the options wrap instead of overlapping.
- The window can be made smaller (down to 220×190). In a very short window the timer shows only the clock and its controls, and a header title that doesn't fit is cut short.

### Fixed

- Mosaic and Cover: the buttons, fields and selected options in the settings and album screens were filled in nearly the same color as their text, which made them unreadable. Fills now always leave the text readable (WCAG AA), and faded text never drops below that contrast.

### Changed

- Mosaic and Cover: while focusing (the album plays), the colors over the cover follow its tone, so a dark cover stays dark. In breaks they take the opposite tone, which sets the break apart. Before, a dark cover could turn light while focusing and dark in breaks.
- The settings fit narrow windows: below a certain width each label goes above its options, and the options wrap instead of overlapping.
- The window can be made smaller (down to 220×190). In a very short window the timer shows only the clock and its controls, and a header title that doesn't fit is cut short.

### Fixed

- Mosaic and Cover: the buttons, fields and selected options in the settings and album screens were filled in nearly the same color as their text, which made them unreadable. Fills now always leave the text readable (WCAG AA), and faded text never drops below that contrast.

### Changed

- Mosaic and Cover: while focusing (the album plays), the colors over the cover follow its tone, so a dark cover stays dark. In breaks they take the opposite tone, which sets the break apart. Before, a dark cover could turn light while focusing and dark in breaks.

### Fixed

- Mosaic and Cover: the buttons, fields and selected options in the settings and album screens were filled in nearly the same color as their text, which made them unreadable. Fills now always leave the text readable (WCAG AA), and faded text never drops below that contrast.

### Changed

- Mosaic and Cover: while focusing (the album plays), the colors over the cover follow its tone, so a dark cover stays dark. In breaks they take the opposite tone, which sets the break apart. Before, a dark cover could turn light while focusing and dark in breaks.

## [0.4.0] - 2026-12-08

### Added

- Sync with the music player (Spotify, TIDAL, Apple Music, a browser…), both ways, through the system's media controls: the focus timer plays and pauses the music, breaks pause it, and picking a song takes the player to it; playing, pausing, changing songs or seeking in the player moves the timer. On by default, in Settings → Music player. On macOS it works with Spotify and Music only.
- "Open in…" under the album, to find it in Spotify, Apple Music, TIDAL, YouTube Music or Deezer.
- Chameleon, Mosaic and Cover layouts, with every color taken from the album cover (its own contrasting colors, plus generated ones for what it lacks): the whole theme with the record, the cover as flat tiles of its colors, or the cover itself behind the clock. Text always keeps enough contrast to read.
- Colors fade smoothly when the album, theme or phase changes.

## [0.3.0] - 2026-12-08

### Fixed

- Version 0.2.0 couldn't load a saved state with an album, so it started from scratch and lost the saved settings and album. Saved states load again (states already reset by 0.2.0 can't be recovered).

### Added

- The Windows executable has its icon and version information.

### Changed

- Fonts: Krona One replaces Panchang, and Outfit now comes from its open source release. Both are under the SIL Open Font License, so they're included in the repository and no download step is needed to build.

## [0.2.0] - 2026-12-08

### Added

- Microsoft Store package (MSIX), built by the release workflow.
- Privacy policy.
- Album search in the web version (through JSONP, as Deezer blocks regular browser requests).

### Fixed

- A search failed with "couldn't connect" when one of the albums had no cover.

## [0.1.0] - 2026-12-08

First public version.

### Added

- Pomodoro timer with focus, short and long breaks, rounds and auto-start.
- Album search through the Deezer API, with search-as-you-type.
- Albums split into focus blocks of about the focus length, cut at the end of a song.
- Now playing: current song, its progress and the album as a bar with the block cuts.
- Vinyl layout with the album cover spinning behind the clock, and a minimal layout.
- Six color themes and English / Spanish translations.
- Custom title bar, rounded frameless window, compact layout for small windows.
- Timer in the macOS menu bar and the Windows notification area.
- App icon.
- Release builds for Windows, Linux and a universal macOS app (Apple Silicon and Intel).

[Unreleased]: https://github.com/guilleixy/groove-pomodoro/compare/v0.4.0...HEAD
[0.4.0]: https://github.com/guilleixy/groove-pomodoro/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/guilleixy/groove-pomodoro/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/guilleixy/groove-pomodoro/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/guilleixy/groove-pomodoro/releases/tag/v0.1.0
