# RyM roadmap

Features planned next, in the order suggested. What's already out is under "Shipped" at the end.

## First
- [ ] **Arabic lyrics translation:** an Arabic line under each line of any song (English, Turkish, Korean...), not only English under Japanese. Decided: only the lyrics sites' own human translations (Musixmatch, Genius Arabic Translations), no machine translation, so a song is never mangled; songs without one show none. Fewer songs get one.

## Strong
- [ ] **Listening party:** a room code opens a link between two RyMs over the internet; whatever either one plays shows and plays on the other, at the same second. Builds on Play along (which needs the same Wi-Fi and account). Needs a relay.

## Nice
- [ ] **Workout mode:** songs at a chosen BPM (the automix already measures it). Medium.

## Later
- [ ] macOS build (needs the `workflow` permission on GitHub).

## Upkeep
- [ ] Split `src/bin/slint/main.rs` and `src/bin/gtk/main.rs` by page.
- [ ] Watch YouTube's SABR streaming and Android's developer verification for sideloaded apps.

## Shipped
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
