# Groove Pomodoro

[![CI](https://github.com/guilleixy/groove-pomodoro/actions/workflows/rust.yml/badge.svg)](https://github.com/guilleixy/groove-pomodoro/actions/workflows/rust.yml)
[![Licencia: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#licencia)

**Un pomodoro que mide el enfoque en álbumes.** Elige un disco, dale al play y trabaja mientras gira: el álbum se reparte en bloques de enfoque con pausas entre medias, y en todo momento ves qué canción debería estar sonando.

[Read in English](README.md)

<p align="center"><img src="docs/screenshot.png" width="320" alt="Groove Pomodoro"></p>

## Funciones

- **Enfoque a la medida del álbum.** Busca cualquier álbum (con la API pública de Deezer) y el disco marca el ritmo: se reparte en bloques de más o menos tu duración de enfoque (un álbum de 50 min con 25 min de enfoque → 2 bloques), cortando al final de una canción para que una pausa nunca deje un tema a medias.
- **Sigue el groove.** Ves la canción que toca, su progreso y el álbum entero como una barra con un trozo por canción. Clica una canción para saltar a ella y cuadrarlo con tu reproductor.
- **Vinilo que gira.** La portada gira como un disco detrás del reloj mientras te concentras (o elige el diseño minimalista).
- **También pomodoro clásico.** Enfoque, pausas corta y larga, rondas y encadenar fases configurables. Sin álbum funciona como un pomodoro normal.
- **El contador fuera de la ventana.** En la barra de menús de macOS, o como icono con los minutos en la bandeja de Windows.
- **Temas e idiomas.** Seis temas de color (Atardecer, Océano, Bosque, Chicle, Noche, Mono), español e inglés.
- **Pequeña y sin marco.** Barra de título propia y redimensionable hasta una ventana mínima que solo muestra lo que cabe.

## Descarga

Descarga la última versión desde [Releases](https://github.com/guilleixy/groove-pomodoro/releases). Ver también la [política de firma de código](README.md#code-signing-policy).

- **macOS** (Apple Silicon e Intel): descarga `…-macos-universal.zip`, descomprímelo y arrastra **Groove Pomodoro.app** a *Aplicaciones*.
  La app no está firmada con una cuenta de desarrollador de Apple, así que la primera vez macOS la bloquea. Permítela una vez:
  1. Abre la app; macOS dirá que no puede verificar al desarrollador. Cierra el aviso.
  2. Ve a *Ajustes del Sistema → Privacidad y seguridad*, baja y pulsa **Abrir igualmente** junto a Groove Pomodoro.

  O desde la Terminal: `xattr -dr com.apple.quarantine "/Applications/Groove Pomodoro.app"`
- **Windows:** descarga `…-windows-msvc.zip`, descomprímelo y ejecuta `groove-pomodoro.exe`. SmartScreen puede avisar de un editor desconocido: *Más información → Ejecutar de todas formas*.
- **Linux:** descarga `…-linux-gnu.tar.gz`, descomprímelo y ejecuta `groove-pomodoro`.

## Compilar desde el código

Necesitas [Rust](https://rustup.rs/) (la versión está fijada en `rust-toolchain.toml` y se instala sola).

- **Windows:** las [Build Tools de Visual Studio](https://visualstudio.microsoft.com/downloads/) con *Desarrollo para el escritorio con C++*. Compila desde PowerShell o cmd: Git Bash trae otro `link.exe` que rompe la compilación.
- **Linux:** `sudo apt-get install libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev libssl-dev`

```sh
git clone https://github.com/guilleixy/groove-pomodoro.git
cd groove-pomodoro
cargo run --release
```

### Versión web

Pruébala en el navegador en **<https://guilleixy.github.io/groove-pomodoro/>**, o en local con [Trunk](https://trunkrs.dev/): `trunk serve`.

La API de Deezer no admite peticiones normales desde otras webs (no envía cabeceras CORS), así que la versión web pide los datos con JSONP. El contador en la barra de tareas solo está en escritorio.

## Uso

| | |
|---|---|
| <kbd>Espacio</kbd> | Empezar / pausar |
| <kbd>Esc</kbd> | Volver al reloj |
| ♫ | Elegir álbum |
| ⚙ | Ajustes: duraciones, diseño, tema, idioma, contador en la barra |
| ↺ / ⏭ | Reiniciar la fase / saltar a la siguiente |

Arrastra la fila de arriba para mover la ventana, doble clic para maximizar y arrastra los bordes para redimensionar.

## Estructura del proyecto

Ver la [sección en inglés](README.md#project-structure).

## Contribuir

Las contribuciones son bienvenidas: errores, ideas, traducciones y código. Lee [CONTRIBUTING.md](CONTRIBUTING.md).

## Créditos

- Datos de álbumes de la [API de Deezer](https://developers.deezer.com/). Este proyecto no está afiliado a Deezer.
- Hecho con [egui y eframe](https://github.com/emilk/egui), a partir de [eframe_template](https://github.com/emilk/eframe_template).
- Fuentes: [Krona One](https://fonts.google.com/specimen/Krona+One) de Sorkin Type y [Outfit](https://github.com/Outfitio/Outfit-Fonts) de The Outfit Project Authors, ambas con [SIL Open Font License](assets/fonts/).
- Paleta de [Color Hunt](https://colorhunt.co/palette/fba17ef7d794ff9a00ee6200).

## Política de firma de código

Firma de código gratuita proporcionada por [SignPath.io](https://about.signpath.io/), certificado de [SignPath Foundation](https://signpath.org/). Los detalles (roles del equipo y proceso) están en la [sección en inglés](README.md#code-signing-policy).

## Privacidad

Groove Pomodoro no recoge ningún dato. Las búsquedas de álbumes van a la API de Deezer. Ver [PRIVACY.md](PRIVACY.md) (en inglés).

## Licencia

Con licencia a tu elección entre

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- Licencia MIT ([LICENSE-MIT](LICENSE-MIT))

Las fuentes de `assets/fonts/` mantienen su propia licencia, la SIL Open Font License 1.1.
