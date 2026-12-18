# RyM roadmap

Features planned next, in the order suggested. What's already out is under "Shipped" at the end.

## First
- [ ] **Arabic lyrics translation:** an Arabic line under each line of any song (English, Turkish, Korean...), not only English under Japanese. Decided: only the lyrics sites' own human translations (Musixmatch, Genius Arabic Translations), no machine translation, so a song is never mangled; songs without one show none. Fewer songs get one.

## Strong
- [ ] **Listening party:** a room code opens a link between two RyMs over the internet; whatever either one plays shows and plays on the other, at the same second. Builds on Play along (which needs the same Wi-Fi and account). Needs a relay.
- [ ] **Real Liquid Glass (PC):** Liquid Glass (Flow, Top, Side) is a cover-tinted see-through panel, a lit rim and a light that follows the pointer; since 2026-12-17 its panels also blur what is behind them for real (Slint 1.19.1's own `backdrop-blur`, Skia only). Left: bending (refraction) what is behind each panel, which Slint can't do. Plan: try a small fork of Slint 1.19.1 first (RyM is on 1.19.1, skia-safe 0.157.0 pinned by Slint; latest skia-safe is 0.159.0, not needed). Skia already has what is needed (`SaveLayerRec::backdrop`, blur, `runtime_shader`) and Slint's Skia renderer already does `save_layer_alpha` for opacity, so a refraction shader next to Slint's `BackdropBlur` item (`i-slint-renderer-skia` `draw_backdrop_blur` already makes the backdrop layer) should be small. If it hits a wall, build "RyM Engine" (own wgpu renderer + cosmic-text for Arabic) and move page by page, lyrics page first. Phone: Compose + AGSL shader (Android 13+), no engine needed. If wgpu is ever needed next to Skia: Slint 1.19.1 supports wgpu 29/30 only (unstable-wgpu-30), not 31. Not started; first check is the compiler side (how a new item is registered).
- [ ] **New mission (2026-12-17): Pure glass (PC).** A Settings switch that makes the glass panels pure glass, with none of the playing song's colors: a neutral tint in place of the cover color, and no blurred cover behind (Liquid Glass and the glass themes). "Accent from the cover" and RyM Expressive stay as they are. A first try was started and stopped before it was built.

## Nice
- [ ] **Workout mode:** songs at a chosen BPM (the automix already measures it). Medium.

## Later
- [ ] macOS build (needs the `workflow` permission on GitHub).

## Upkeep
- [ ] Watch YouTube's SABR streaming and Android's developer verification for sideloaded apps.
  - 2026-12-17: visionOS links still play to the end (no SABR for it); YouTube Music's web player fails because the bundled yt-dlp solver (`assets/ejs`, from Nov 9) breaks on the new player script (`a.addOnDisposeCallback is not a function`): update it to ejs 0.9.0 (Dec 5). TV player: "The page needs to be reloaded". Android verification: enforced first in Brazil, Indonesia, Singapore and Thailand (from Sep 30 2026), everywhere in 2027; until RyM's developer is verified, phones need the one-time "unverified developers" flow (24 h wait) or ADB.

## Shipped
- **Slint and GTK apps split by page** (upkeep): `main.rs` is the start-up and shared state, each page or part in its own file.
- **Phone downloads finish in the background:** a song download goes on after RyM is swiped away, music playing or not.
- **Customizable terminal app:** your own theme colors, border style, your own keys, and Nerd Font icons, all from Settings.
- **Search finds playlists** (PC): next to songs and videos, with a Playlists chip (7.7.3).
- **Now playing on Discord:** an opt-in setting that posts the playing song to RyM huB's `now-playing` room, with the cover and a "Play in RyM" link, through a relay that keeps the webhook.
- **Smart offline:** on Wi-Fi and charging, the phone downloads your top songs by RaM points by itself.
- **AutoEq for headphones:** pick your headphone model and RyM applies its correction from the open AutoEq database.
- **Smart playlists:** rules like "high RaM points, not heard this month" or "all by one artist", updating by themselves.
- **RyM Wrapped:** the year in shareable cards, like the monthly Rewind.
- **Quick Settings tile (phone):** play, pause and like without opening the app.
- **Screen saver mode (PC):** lyrics and cover full screen when idle with music playing.
