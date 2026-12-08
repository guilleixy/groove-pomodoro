# Groove Pomodoro

[![CI](https://github.com/guilleixy/groove-pomodoro/actions/workflows/rust.yml/badge.svg)](https://github.com/guilleixy/groove-pomodoro/actions/workflows/rust.yml)
[![Licencia: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#licencia)

**Un pomodoro que mide el enfoque en álbumes.** Elige un disco, dale al play y trabaja mientras gira: el álbum se reparte en bloques de enfoque con pausas entre medias, y en todo momento ves qué canción debería estar sonando.

[Read in English](README.md)

<p align="center"><img src="docs/demo.gif" width="360" alt="Groove Pomodoro: buscar un álbum, elegirlo y poner en marcha el reloj mientras gira el disco"></p>

## Funciones

- **Enfoque a la medida del álbum.** Busca cualquier álbum (con la API pública de Deezer), o pega un enlace de Deezer, Spotify o TIDAL a un álbum o playlist, y el disco marca el ritmo: se reparte en bloques de más o menos tu duración de enfoque (un álbum de 50 min con 25 min de enfoque → 2 bloques), cortando al final de una canción para que una pausa nunca deje un tema a medias.
- **Sigue el groove.** Ves la canción que toca, su progreso y el álbum entero como una barra con un trozo por canción. Clica una canción para saltar a ella.
- **Sincronizado con tu reproductor.** El temporizador y el reproductor que uses (Spotify, TIDAL, Apple Music, YouTube Music en el navegador…) van a la par, en los dos sentidos: empieza o pausa el enfoque y la música empieza o se pausa, las pausas la paran y clicar una canción lleva el reproductor a ella. Pausa la música, salta una canción o muévete por ella en el reproductor y el temporizador la sigue. Va por los controles multimedia del sistema, así que no hay que conectar ninguna cuenta. «Abrir en…» busca el álbum en tu servicio. En macOS solo se pueden sincronizar Spotify y Música (macOS no deja a las apps controlar otros reproductores).
- **Spotify, a fondo.** En la app de escritorio, conecta tu cuenta de Spotify Premium y el temporizador pone cualquier álbum o playlist en la canción y el segundo exactos, en cualquier dispositivo. Tus playlists y álbumes guardados aparecen al elegir música, y la pestaña «Sonando» muestra tu cola.
- **Playlists de TIDAL.** En la app de escritorio, conecta tu cuenta de TIDAL y tus playlists y álbumes guardados aparecen al elegir música, y se abren los enlaces de TIDAL que pegues. La app de TIDAL sigue al temporizador por los controles multimedia del sistema (la API de TIDAL no controla la reproducción).
- **Haz groove con lo que suena.** Un clic y el álbum o la playlist que suena pasa a ser el disco del temporizador, desde donde va la música.
- **Vinilo que gira.** La portada gira como un disco detrás del reloj mientras te concentras (o elige el diseño minimalista).
- **Vestida como el álbum.** Tres diseños toman los colores de la portada, eligiendo sus propios colores en contraste para el enfoque, las pausas y el texto (e inventando los que le falten):
  - **Camaleón:** el tema entero, con el vinilo.
  - **Mosaico:** la portada como baldosas planas de sus colores detrás del reloj.
  - **Portada:** la portada tal cual detrás del reloj.

  El texto siempre mantiene contraste suficiente para leerse, y los colores cambian con una transición suave al cambiar de álbum o de fase.
- **También pomodoro clásico.** Enfoque, pausas corta y larga, rondas y encadenar fases configurables. Sin álbum funciona como un pomodoro normal.
- **El contador fuera de la ventana.** En la barra de menús de macOS, o como icono con los minutos en la bandeja de Windows.
- **Temas e idiomas.** Seis temas de color (Atardecer, Océano, Bosque, Chicle, Noche, Mono) y seis idiomas: español, inglés, francés, alemán, italiano y portugués (el del sistema, si es uno de ellos).
- **Pequeña y sin marco.** Barra de título propia y redimensionable hasta una ventana mínima que solo muestra lo que cabe.

## Descarga

Descarga la última versión desde [Releases](https://github.com/guilleixy/groove-pomodoro/releases).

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
- **Linux:** `sudo apt-get install libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev libssl-dev libasound2-dev`

```sh
git clone https://github.com/guilleixy/groove-pomodoro.git
cd groove-pomodoro
cargo run --release
```

### Spotify

Spotify solo aparece en los ajustes si la app se compila con el Client ID de una app de Spotify (la Web API de Spotify no tiene claves compartidas):

1. Entra en <https://developer.spotify.com/dashboard> con una cuenta **Premium** y pulsa **Create app**.
2. Añade `http://127.0.0.1:43117/callback` como **Redirect URI** (exactamente así: Spotify no acepta `localhost`), marca **Web API** y guarda.
3. Copia el **Client ID** y compila la app con él: copia `.env.example` a `.env` (git lo ignora) y pon ahí `GROOVE_SPOTIFY_CLIENT_ID`, o define esa variable de entorno. El workflow de releases lo toma de la variable del repositorio con el mismo nombre.
4. Mientras la app de Spotify esté en *Development mode*, solo pueden entrar las cuentas que añadas en su **User Management** (cinco como mucho).

### TIDAL

Igual que Spotify, TIDAL solo aparece en los ajustes si la app se compila con el Client ID de una app de TIDAL:

1. Entra en <https://developer.tidal.com/dashboard> y crea una app.
2. Añade `http://127.0.0.1:43117/callback` como **Redirect URI** y dale los scopes `user.read`, `collection.read` y `playlists.read`.
3. Pon su **Client ID** como `GROOVE_TIDAL_CLIENT_ID` en `.env` (o en el entorno, o en la variable del repositorio con el mismo nombre para las releases).

Los Client ID no son secretos: el login usa PKCE, que no necesita client secret. Spotify y TIDAL solo funcionan en la app de escritorio (el login pasa por una dirección local).

### Versión web

Pruébala en el navegador en **<https://guilleixy.github.io/groove-pomodoro/>**, o en local con [Trunk](https://trunkrs.dev/): `trunk serve`.

La API de Deezer no admite peticiones normales desde otras webs (no envía cabeceras CORS), así que la versión web pide los datos con JSONP. El contador en la barra de tareas solo está en escritorio.

## Uso

| | |
|---|---|
| <kbd>Espacio</kbd> | Empezar / pausar |
| <kbd>Esc</kbd> | Volver al reloj |
| ♫ | Elegir álbum o playlist, o hacer groove con lo que suena |
| ⚙ | Ajustes: duraciones, diseño, tema, idioma, contador en la barra |
| ↺ / ⏭ | Reiniciar la fase / saltar a la siguiente |

Arrastra la fila de arriba para mover la ventana, doble clic para maximizar y arrastra los bordes para redimensionar.

## Estructura del proyecto

Ver la [sección en inglés](README.md#project-structure).

## Contribuir

Las contribuciones son bienvenidas: errores, ideas, traducciones y código. Lee [CONTRIBUTING.md](CONTRIBUTING.md).

## Créditos

- Datos de álbumes de la [API de Deezer](https://developers.deezer.com/), y de la [Web API de Spotify](https://developer.spotify.com/documentation/web-api) y la [API de TIDAL](https://developer.tidal.com/) si las conectas. Este proyecto no está afiliado a Deezer, Spotify ni TIDAL.
- Hecho con [egui y eframe](https://github.com/emilk/egui), a partir de [eframe_template](https://github.com/emilk/eframe_template).
- Fuentes: [Krona One](https://fonts.google.com/specimen/Krona+One) de Sorkin Type y [Outfit](https://github.com/Outfitio/Outfit-Fonts) de The Outfit Project Authors, ambas con [SIL Open Font License](assets/fonts/).
- Paleta de [Color Hunt](https://colorhunt.co/palette/fba17ef7d794ff9a00ee6200).

## Privacidad

Groove Pomodoro no recoge ningún dato. Las búsquedas van a la API de Deezer, lo que suena en tu reproductor solo se lee en tu ordenador y, si conectas Spotify o TIDAL, sus llamadas van directas a ellos. Ver [PRIVACY.md](PRIVACY.md) (en inglés).

## Licencia

Con licencia a tu elección entre

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- Licencia MIT ([LICENSE-MIT](LICENSE-MIT))

Las fuentes de `assets/fonts/` mantienen su propia licencia, la SIL Open Font License 1.1.
