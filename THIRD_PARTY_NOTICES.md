# Third-party notices

RyM's own source code is under the MIT License (see `LICENSE`). The apps are built with the
open-source work listed here, each under its own license.

## Which license each app is under

| App | License | Why |
|---|---|---|
| RyM Slint (Windows, Linux) | MIT, with Slint under its Royalty-free License 2.0 | Slint asks for attribution. The app shows it in Settings → About (the `AboutSlint` panel). |
| RyM GTK (Linux) | MIT | GTK and WebKitGTK are LGPL and linked dynamically. |
| RyM terminal | MIT | |
| RyM for Android (the APK) | **GPL-3.0** as a whole | It includes NewPipe Extractor, which is GPL-3.0. The full text is in `LICENSES/GPL-3.0.txt`, and the complete source is in this repository. |

## Bundled with the apps

| What | License | Where |
|---|---|---|
| Roboto (font) | Apache License 2.0 | `ui/fonts/LICENSE-roboto.txt` |
| Chathura (font) | SIL Open Font License 1.1 | `ui/fonts/OFL-chathura.txt` |
| Doto (font) | SIL Open Font License 1.1 | `ui/fonts/OFL-doto.txt` |
| Noto Sans JP (font, Linux builds) | SIL Open Font License 1.1 | `OFL.txt` next to it in the AppImage and the tar.gz |
| Ionicons 7.4.0, by Ionic (the Slint app's icons) | MIT | `ui/icons/LICENSE-ionicons.txt` |
| yt-dlp's challenge solver (github.com/yt-dlp/ejs) | Unlicense | `assets/ejs/LICENSE` |
| meriyah (inside the solver) | ISC | `assets/ejs/LICENSE` |
| astring (inside the solver) | MIT | `assets/ejs/LICENSE` |
| QuickJS-NG (inside the `rquickjs` library), by Fabrice Bellard, Charlie Gordon and the QuickJS-NG contributors: runs the solver when Node.js isn't installed | MIT | its source and license are in `rquickjs-sys` on crates.io |
| The ytmusicapi bridge (`assets/ytm_bridge.py`, PC apps) | MIT (RyM's own) | — |
| ytmusicapi, by sigma67 (github.com/sigma67/ytmusicapi): installed with pip on the PC | MIT | its `ytmusicapi-*.dist-info/licenses` folder |

## Installed separately, only if you ask

| What | License | How |
|---|---|---|
| rustypipe-botguard (codeberg.org/ThetaDev/rustypipe-botguard), by ThetaDev, for PO Tokens on Windows | MIT | Settings → Network & Parsers → "PO Token helper" downloads its published build (checked by SHA-256) into RyM's data folder; run as a separate program |
| bgutil-ytdlp-pot-provider (github.com/Brainicism/bgutil-ytdlp-pot-provider), for PO Tokens on other systems | GPL-3.0 | Settings → Network & Parsers → "PO Token helper" clones and builds it in its own folder (`~/bgutil-ytdlp-pot-provider`); RyM runs it as a separate program and never includes it. |

## Rust libraries (PC apps)

Most are under MIT or Apache-2.0. The ones under other licenses:

- **Slint** (`slint`, `i-slint-*`): GPL-3.0-only, or the Slint Royalty-free License 2.0, or the Slint Software License 3.0. RyM uses the royalty-free license and shows the attribution in the app.
- **MPL-2.0** (unmodified; their source is on crates.io): `symphonia` and its codecs, `cssparser`, `cssparser-macros`, `selectors`, `dtoa-short`, `option-ext`.
- **BSD-3-Clause**: `tiny-skia`, `tiny-skia-path`, `opusic-sys` (libopus), `subtle`, `bindgen`.
- **BSD-2-Clause**: `arrayref`.
- **ISC**: `libloading`, `rustls-webpki`, `untrusted`.
- **Zlib**: `zlib-rs`, `slotmap`, `foldhash`, `const_format`, `konst`.
- **BSL-1.0**: `clipboard-win`, `error-code`.
- **Unicode-3.0**: the ICU4X crates (`icu_*`, `zerovec`, `yoke`, `tinystr`, `litemap`, `writeable`, `zerofrom`, `zerotrie`, `potential_utf`, `fixed_decimal`).

To list every Rust library with its license, run `cargo metadata --format-version 1`.

## Android libraries

| Library | License |
|---|---|
| NewPipe Extractor (TeamNewPipe) | GPL-3.0 |
| nanojson (TeamNewPipe fork) | Apache-2.0 |
| AndroidX, Jetpack Compose and Media3 (Google) | Apache-2.0 |
| Kotlin, kotlinx.coroutines and kotlinx.serialization (JetBrains) | Apache-2.0 |
| OkHttp (Square) | Apache-2.0 |
| Coil | Apache-2.0 |

## Data and services

- **SponsorBlock** (sponsor.ajay.app): the "skip non-music parts" segments come from SponsorBlock's database. That data is licensed CC BY-NC-SA 4.0 (sponsor.ajay.app/database). RyM asks with a hashed prefix of the video id and keeps nothing.
- **YouTube Music, YouTube, LRCLIB, the Internet Archive, Last.fm and Discord** are third-party services. RyM isn't affiliated with or endorsed by any of them, and their names are their owners' trademarks.
