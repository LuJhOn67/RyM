<div align="center">

# RyM

**An ad-free YouTube Music player for Windows, Linux and Android, written in Rust.**
Your own account and library, synced lyrics, smart suggestions, eight color themes, and a sound
engine that mixes songs like a DJ.

[**العربية**](#بالعربية) · [**Download**](../../releases/latest) · [**Discord**](https://discord.gg/MruRQzuSrd) · [Screenshots](#screenshots) · [Build](#build)

![RyM Slint](docs/screenshots/slint-dusk.jpg)

</div>

> **8.0 is out**, for computers and Android. It also carries **RyM Engine REV2** (`RyM-Engine-REV2.exe`), a Windows player drawn by our own engine, still experimental.

## The apps

| App | Platform | What it is |
|---|---|---|
| **RyM Slint** | Windows, Linux | The main window app: the playing song beside Up next, similar songs and the artist's songs. Five layouts (Dusk, Noir, Flow, Top, Side), eight color themes and Liquid Glass. |
| **RyM for Android** | Android 10+ | The phone app (Kotlin, Jetpack Compose), in `android/`. |
| **RyM GTK** | Linux | A GTK 4 window app, with the same color themes. |
| **RyM** | Windows, Linux | The same player in the terminal. |

All the apps share one core: the same account, queue rules, suggestions, lyrics sources, sound
settings and plugins.

## Screenshots

### The new interface: RyM Engine (in development)

RyM's next interface, drawn by its own renderer. It is not in the releases' main apps yet. The player is in [engine-player/](engine-player), the renderer in [rym-engine](https://github.com/LuJhOn67/rym-engine).

واجهة ريم الجاية، ترسمها محرك خاص بيها. بعدها قيد التطوير. المشغّل بمجلد [engine-player/](engine-player)، ومحرك الرسم بريبو [rym-engine](https://github.com/LuJhOn67/rym-engine).

#### Linux (preview) · لينكس (تجريبي)

One script installs the few libraries RyM Engine needs and the ready-made player (nothing is compiled).
On KDE and Hyprland (Arch and CachyOS) it can also add the desktop refraction, or only that, for an
engine you already have. It needs x86_64 and glibc 2.39 or newer. To update, download it again and run it.

سكربت واحد ينزّل المكتبات الأساسية ونسخة RyM Engine الجاهزة (بدون بناء). وعلى KDE و Hyprland
(Arch و CachyOS) يضيف انكسار سطح المكتب، أو الانكسار وحده إذا المشغّل عندك. يحتاج x86_64 و
glibc 2.39 أو أحدث. وللتحديث نزّل السكربت من جديد وشغّله.

```sh
curl -fLO https://raw.githubusercontent.com/LuJhOn67/RyM/main/packaging/rym-setup.sh
bash rym-setup.sh
```

##### pacman repository (Arch, CachyOS) · مستودع pacman

RyM Engine and the Hyprland add-on then update with your system. The packages are signed; adding a
repository lets it install software as root, so check the key's fingerprint is the one below.

بعدها المحرك وإضافة Hyprland يتحدثون ويه تحديث النظام. الحزم موقّعة، وإضافة أي مستودع تنطيه صلاحية
تنصيب بـ root، فتأكد إن بصمة المفتاح هي المكتوبة هنا.

```sh
curl -fLO https://github.com/LuJhOn67/RyM/releases/download/pacman/rym.gpg
gpg --show-keys rym.gpg          # 1B48B77C82E135D604E60CA5C7BF18D1EA69B2CD
sudo pacman-key --add rym.gpg
sudo pacman-key --lsign-key 1B48B77C82E135D604E60CA5C7BF18D1EA69B2CD
printf '\n[rym]\nSigLevel = Required\nServer = https://github.com/LuJhOn67/RyM/releases/download/pacman\n' | sudo tee -a /etc/pacman.conf
sudo pacman -Syu rym-engine rym-hyprglass   # rym-hyprglass: only on Hyprland
```

| Home | Lyrics |
|---|---|
| ![Home](docs/screenshots/engine-home.jpg) | ![Lyrics](docs/screenshots/engine-lyrics.jpg) |
| ![Expressive layout](docs/screenshots/engine-expressive.jpg) | ![Lyrics](docs/screenshots/engine-lyrics-2.jpg) |

| NieR | NieR Light |
|---|---|
| ![NieR](docs/screenshots/engine-nier.jpg) | ![NieR Light](docs/screenshots/engine-nier-light.jpg) |

| OLED Black | Stellar Neon |
|---|---|
| ![OLED Black](docs/screenshots/engine-oled.jpg) | ![Stellar Neon](docs/screenshots/engine-neon.jpg) |

| Lo-Fi Rain | Ashen Remorse |
|---|---|
| ![Lo-Fi Rain](docs/screenshots/engine-lofi.jpg) | ![Ashen Remorse](docs/screenshots/engine-ashen.jpg) |

| Aqua Glass | Frosted Glass |
|---|---|
| ![Aqua Glass](docs/screenshots/engine-aqua.jpg) | ![Frosted Glass](docs/screenshots/engine-frosted.jpg) |

| Listening history | |
|---|---|
| ![Listening history](docs/screenshots/engine-history.jpg) | |

### Layouts

| Dusk | Noir |
|---|---|
| ![Dusk](docs/screenshots/slint-dusk.jpg) | ![Noir](docs/screenshots/slint-noir.jpg) |
| **Flow** | **Top** |
| ![Flow](docs/screenshots/slint-flow.jpg) | ![Top](docs/screenshots/slint-top.jpg) |
| **Side** | **Flow with Liquid Glass** |
| ![Side](docs/screenshots/slint-side.jpg) | ![Liquid Glass](docs/screenshots/slint-liquid-glass.jpg) |

| Synced lyrics (Japanese with romaji and English) | Home: suggestions by RaM points |
|---|---|
| ![Lyrics](docs/screenshots/slint-lyrics.jpg) | ![Home](docs/screenshots/slint-home.jpg) |

### The eight color themes

| OLED Black | Frosted Glass | Tactical Beige |
|---|---|---|
| ![OLED Black](docs/screenshots/theme-oled-black.jpg) | ![Frosted Glass](docs/screenshots/theme-frosted-glass.jpg) | ![Tactical Beige](docs/screenshots/theme-tactical-beige.jpg) |
| **Stellar Neon** | **Lo-Fi Rain** | **Aqua Glass** |
| ![Stellar Neon](docs/screenshots/theme-stellar-neon.jpg) | ![Lo-Fi Rain](docs/screenshots/theme-lo-fi-rain.jpg) | ![Aqua Glass](docs/screenshots/theme-aqua-glass.jpg) |
| **Manga Ink** | **Ashen Remorse** | |
| ![Manga Ink](docs/screenshots/theme-manga-ink.jpg) | ![Ashen Remorse](docs/screenshots/theme-remorse.jpg) | |

### Extras

| Vinyl record | Liquid Aurora |
|---|---|
| ![Vinyl](docs/screenshots/feature-vinyl.jpg) | ![Aurora](docs/screenshots/feature-aurora.jpg) |

### On the phone

| OLED Black | Lo-Fi Rain | | |
|---|---|---|---|
| ![](docs/screenshots/phone-player-oled-black.jpg) | ![](docs/screenshots/phone-player-lo-fi-rain.jpg) | | |
| **Frosted Glass** | **Vinyl record** | **Liquid Aurora** | **Search, Aqua Glass** |
| ![](docs/screenshots/phone-player-frosted-glass.jpg) | ![](docs/screenshots/phone-player-vinyl.jpg) | ![](docs/screenshots/phone-player-aurora.jpg) | ![](docs/screenshots/phone-search-aqua-glass.jpg) |

## Features

**Your music**
- Sign in with Google: liked songs, playlists, likes and history stay in sync with YouTube Music. You can also listen without an account.
- **Songs on this device**: "On this device" in the Library plays your Music folder and any folders you add in Settings. Files opened with RyM Slint play too.
- Search (with suggestions and history), playlists, albums, artists, Spotify and SoundCloud links.
- Picks up where you left off: the same song, second and queue.

**Smart suggestions: RaM points**
- Every song earns points when you play it and hear it to the end, and loses them when you skip it in its first seconds. 30% of every change goes to its artist, so new songs by artists you love come up first.
- A song you just played rests for six hours, and points fade a little each day, so the same songs don't top every list.
- "Recommend more" and "Don't recommend" in a song's menu, and buttons in Settings to reset all points or only the negative ones.

**RyM AI (optional, with your own key)**
- Tells apart the artists RyM doesn't know (songs, Husseini, Quran, nasheeds or talks), orders Up next by mood and language, and adds an "AI picks for you" shelf. Your own choice always comes first.
- Gemini, Groq and OpenRouter have free keys; DeepSeek, Ollama on your computer, or any address that speaks the chat completions API work too. The model is picked by itself (the newest that fits), or by you.
- Light on the free limits: clear words are recognized without asking, artists go 20 to 30 per question and only once, Up next goes 15 songs at a time, and answers are short plain lines. A busy model gets one fallback, then the AI rests and RaM points carries on alone.
- Only song titles and artists are sent, and the key is kept encrypted.

**Lyrics**
- Synced lyrics from LRCLIB, NetEase and KuGou (asked at once), then Genius and YouTube Music. One button per source.
- Japanese lyrics with romaji and an English translation under each line.
- Floating lyrics: an always-on-top line on the PC, and a draggable pill on the phone.

**Sound**
- **Smart Automix**: songs change like a DJ mix. They start when the old one fades out, on the beat, with the outgoing bass filtered out and close tempos matched.
- Crossfade, skip silence, a 5-band equalizer, even loudness, and speed and pitch apart (Normal, Nightcore, Slowed). A speed button sits next to the heart.
- Repeat all or repeat one, a sleep timer, and an alarm.
- Plays songs as YouTube sends them (Opus first, the best format it has), with no re-encoding.

**Looks**
- Five layouts on the PC (Dusk, Noir, Flow, Top, Side) and eight color themes: OLED Black, Frosted Glass, Tactical Beige, Stellar Neon, Lo-Fi Rain, Aqua Glass, Manga Ink and Ashen Remorse. The phone has six of them (all but Tactical Beige and Manga Ink).
- **Liquid Glass** (PC and phone): see-through glass tinted by the cover, with a lit rim, over the blurred cover; on the panels only or everywhere. On Windows 11 it works with Windows' own Acrylic; on the phone the blur is real on Android 12 and newer.
- **RyM Material** on the phone: Material You colors from your wallpaper, the song's cover or a color you pick; light, dark or like the phone; Tonal, Vibrant or Greys, and pure black.
- **RyM Expressive** on the phone: RyM Material's colors with rounder, bolder shapes: a floating tab bar, recent songs as tinted pills and a week of listening on Home, and a player in the cover's colors with big rounded buttons.
- **Liquid Aurora**: the cover's four main colors glow behind everything and pulse with the bass.
- **Vinyl record**: the cover turns like a record, faster with Nightcore and slower with Slowed.
- Frosted glass over the cover, and glowing frames in the cover's color.
- **See-through window on Windows**: Mica, Acrylic or "Clear, no blur", with an amount you set, your own background blur, and **Pure glass** without the song's colors. While the background blur runs, RyM is left out of screenshots and screen recording.
- **Animations**: lyrics and Up next fade in, and the playing page grows out of the player bar.
- Themes travel as `.json` files: export one on the PC and import it on the phone, or the other way round.
- English and Arabic: short modern Arabic, proper Arabic plurals, Western digits, and the layout right to left while the seekbar, time and playback buttons stay left to right. On Windows the title bar follows the system's light or dark mode.

**Between your devices**
- **Seamless Music**: open RyM on the phone and it takes the song playing on the PC, at the same second, and the other way round (same Wi-Fi and account).

**Finding songs: RyM's own engine first**
- Search, radio and mixes come from RyM's built-in engine (InnerTube), on the PC and the phone. The phone carries no Python.
- On the PC, [ytmusicapi](https://github.com/sigma67/ytmusicapi) stands in if the built-in engine fails, without interrupting you (it needs Python).
- **Settings → Network & Parsers (PC):**
  - **Song finder:** Auto (the built-in one, ytmusicapi when it fails), ytmusicapi only, or the built-in one only.
  - **Update parsers:** brings yt-dlp and ytmusicapi to their newest and clears saved answers.

**Sign-in security**
- **Windows:** your Google sign-in is encrypted with DPAPI, tied to your Windows account. Copied to another PC or opened from another Windows account, it can't be read.
- **Android:** it's encrypted with a key kept in the Android Keystore, which never leaves the phone.
- **Linux:** the file is readable only by your user. In RyM Engine and the other Linux apps, without Chrome or Edge, signing in opens YouTube Music in your own Firefox and reads that site's cookies from your profile (this needs `sqlite3`).

**More**
- Your listening stats: time this month and in all, and your top songs and artists.
- Share a song as a picture or copy its link. Discord status with "Play this song" and "Get RyM" buttons. Last.fm scrobbling.
- Closing the window keeps the music playing from the tray (or quits, as you choose).
- Plugins: video player and downloader, Spotify to YouTube Music, SoundCloud. Optional playback in VLC.
- Downloads go to `Music\RymPlayer`. Updates are checked from inside the app.
- **Sound only from a link** (with the video plugin): saves just the sound.

## Download

Get the files from [Releases](../../releases/latest):

| File | For |
|---|---|
| `RyM-Slint.exe` | Windows: run it (one file) |
| `RyM.exe` | Windows: the terminal app (in Windows Terminal) |
| `RyM-Android-<version>.apk` | Android: install it on the phone |
| `RyM-Slint-x86_64.AppImage` | Linux: RyM Slint, the same window app as on Windows (`chmod +x`, then run it) |
| `RyM-x86_64.AppImage` | Linux: RyM GTK (`chmod +x RyM-x86_64.AppImage`, then run it) |
| `RyM-linux-x86_64.tar.gz` | Linux: the same apps unpacked, on the system's GTK 4 (see its README.txt; `./install-deps.sh` installs WebKitGTK and the rest) |
| `RyM-x86_64.rpm` | Fedora, Nobara, openSUSE: `sudo dnf install ./RyM-x86_64.rpm` |
| `RyM-x86_64.pkg.tar.zst` | Arch, CachyOS, Manjaro: `sudo pacman -U RyM-x86_64.pkg.tar.zst` |
| `RyM-x86_64.deb` | Ubuntu 24.04+, Debian 13+, Mint 22+: `sudo apt install ./RyM-x86_64.deb` |

**Linux packages** (.rpm, .pkg.tar.zst, .deb) install the libraries RyM needs by themselves, put RyM and RyM GTK in the app menu, and open `rym://` links; RyM updates from the same kind of package.

**Linux:** the AppImage carries GTK 4 and the fonts it needs (Japanese included). It needs FUSE 2
(`libfuse2`; without it, run it with `--appimage-extract-and-run`), ALSA (with `pipewire-alsa` or
`pulseaudio-alsa`), and WebKitGTK 4.1 for the Google sign-in window. Media keys work through MPRIS.

**RyM Engine REV2:** `RyM-Engine-REV2.exe` on the [releases page](../../releases/latest) is an experimental Windows player drawn by our new engine (liquid glass, the desktop refracted through the window, rain on the glass). It uses the same data as RyM, so copy `%LOCALAPPDATA%\RymPlayer\data` before you try it and don't run both at once. It links with the phone and updates itself. Its code: [rym-engine](https://github.com/LuJhOn67/rym-engine).

**Optional:** [yt-dlp](https://github.com/yt-dlp/yt-dlp) (`pip install -U yt-dlp`, with Node.js) for
the video plugin, and as a backup when YouTube refuses a stream. [Python](https://www.python.org) on
the PC lets RyM use ytmusicapi as a backup. The Google sign-in window on Windows needs WebView2 (built into Windows 11).

Settings, sign-in data and the song cache live in `%LOCALAPPDATA%\RymPlayer` (Windows) and
`~/.local/share/rymplayer` (Linux).

## Keys

**RyM Slint:** `Space` play/pause, `←` `→` skip back/forward (5 s; 10, 15 or 30 in Settings), `↑` `↓` volume, `Tab` to a time or volume slider then the arrows to move it, `Ctrl` `+` / `-` / `0` app size, `Ctrl+T` next theme.

**Terminal:**

| Key | Action | Key | Action |
|---|---|---|---|
| `↑` `↓` / `j` `k` | Move | `l` | Like |
| `Tab` | Library / songs | `r` | Radio from the song |
| `Enter` | Open / play | `o` | Song menu |
| `Space` | Pause | `a` | Add to a playlist |
| `n` / `p` | Next / previous | `Q` | Up next |
| `←` `→`, `0`–`9` | Seek | `L` | Lyrics source |
| `+` / `-` | Volume | `[` `]` | Speed (Normal, Nightcore, Slowed) |
| `/` | Search | `z` | Sleep timer |
| `R` | Your recap | `h` | History |
| `d` / `D` | Download song / all liked | `s` | Share |
| `A` | Go to the artist | `F5` / `u` | Refresh |
| `P` | Plugins | `U` | Updates |
| `,` | Settings | `q` | Quit |

## Known issues

- **RyM Slint (PC): scrolling isn't smooth.** Moving a list up or down, by dragging or with the mouse wheel, stutters. Being worked on.

## Build

```sh
cargo build --release --bin RyM-Slint --features slint-ui                          # window app
cargo build --release --bin RyM                                                    # terminal
cargo build --release --no-default-features --features gtk-ui --bin RymPlayer-GTK  # GTK (Linux)
cd android && ./gradlew assembleRelease                                            # phone
```

- **Windows** needs the Visual Studio C++ build tools. CMake compiles libopus; `.cargo/config.toml`
  points at the copy in the Build Tools, so change it if yours is elsewhere.
- **Linux:** `packaging/` has the scripts that build on Ubuntu (WSL works) and pack the tar.gz and
  the AppImage.
- **Tests:** `cargo test --lib` (offline), `cargo test -- --ignored --nocapture` (live), and
  `./gradlew testReleaseUnitTest` for the phone.
- **GitHub Actions** builds every push for Windows, Linux and Android, runs the tests and keeps the
  programs on the run's page. A version tag (`v7.1.3`) publishes a release with the files; a tag
  with a dash (`v7.2.0-beta`) publishes a pre-release.
- `RyM-Slint --render out.png <layout> [page] ["Theme name"] [vinyl|aurora|liquid1|liquid2|compact|arabic|toast]`
  draws the window with sample songs, without opening it (layouts: 0 Dusk, 3 Noir, 4 Flow, 5 Top,
  6 Side). The PC screenshots above come from it.

---

<div dir="rtl">

## بالعربية

**RyM** مشغّل لـ YouTube Music بلا إعلانات، يعمل على ويندوز ولينكس وأندرويد، ومكتوب بلغة Rust. يتيح لك
حسابك ومكتبتك، وكلمات أغانٍ متزامنة، واقتراحات ذكية، وثمانية ثيمات لونية، ومحرّك صوت يدمج الأغاني
كما يفعل منسّقو الموسيقى. ويضمّ أيضًا تشغيلًا بلا فواصل بين الأغاني، وLast.fm، و«الموسيقى المتصلة» التي تنقل
الأغنية بين الهاتف والحاسوب.

[التنزيل](../../releases/latest) · [الدسكورد](https://discord.gg/MruRQzuSrd) · [الصور](#screenshots)

> **صدر 8.0** للحاسبة والأندرويد. ويأتي معه **RyM Engine REV2** (`RyM-Engine-REV2.exe`): مشغّل لويندوز يرسمه محرّكنا الخاص، وما زال تجريبيًا.

### التطبيقات

| التطبيق | النظام | الوصف |
|---|---|---|
| **RyM Slint** | ويندوز، لينكس | التطبيق الرئيسي: الأغنية الحالية بجانب قائمة «التالي» والأغاني المشابهة وأغاني الفنان نفسه، بخمس واجهات (Dusk وNoir وFlow وTop وSide) وثمانية ثيمات لونية وLiquid Glass. |
| **RyM للهاتف** | أندرويد 10 فأحدث | تطبيق الهاتف (Kotlin وJetpack Compose)، في مجلد `android/`. |
| **RyM GTK** | لينكس | تطبيق نوافذ بـ GTK 4، بالثيمات اللونية نفسها. |
| **RyM** | ويندوز، لينكس | المشغّل نفسه داخل الطرفية. |

تشترك التطبيقات كلها في نواة واحدة: الحساب نفسه، وقواعد قائمة التشغيل، والاقتراحات، ومصادر الكلمات،
وإعدادات الصوت، والإضافات.

### المميزات

**موسيقاك**
- تسجيل الدخول بحساب Google، فتبقى الأغاني المعجَب بها وقوائم التشغيل وسجل الاستماع متزامنة مع YouTube Music. ويمكنك الاستماع دون حساب أيضًا.
- **أغاني جهازك**: قسم «على هذا الجهاز» في المكتبة يشغّل مجلد الموسيقى وأي مجلدات تضيفها من الإعدادات، ويشغّل RyM Slint أي ملف صوتي تفتحه به.
- البحث مع الاقتراحات والسجل، وقوائم التشغيل والألبومات والفنانين، وروابط Spotify وSoundCloud.
- يكمل من حيث توقفت: الأغنية نفسها والثانية نفسها وقائمة التشغيل نفسها.

**اقتراحات ذكية: نظام RaM points**
- تكسب كل أغنية نقاطًا حين تشغّلها وحين تسمعها حتى النهاية، وتخسر نقاطًا حين تتخطاها في ثوانيها الأولى. ويذهب 30% من كل تغيير إلى فنانها، فتظهر أولًا الأغاني الجديدة لفنانيك المفضّلين.
- تستريح الأغنية التي سمعتها للتو ست ساعات، وتخفّ النقاط قليلًا كل يوم، حتى لا تتصدّر الأغاني نفسها كل قائمة.
- خيارا «اقترح أكثر» و«لا تقترح» في قائمة الأغنية، وزرّان في الإعدادات لتصفير كل النقاط أو السالبة منها فقط.

**RyM AI (اختياري، بمفتاحك)**
- يميّز الفنانين الذين لا يعرفهم RyM (أغانٍ أو حسيني أو قرآن أو أناشيد أو محاضرات)، ويرتّب «التالي» حسب الجو واللغة، ويضيف رف «مختارات الذكاء الاصطناعي». واختيارك يبقى أولًا دائمًا.
- مفاتيح مجانية من Gemini وGroq وOpenRouter، ويعمل أيضًا مع DeepSeek وOllama على حاسوبك وأي عنوان يدعم chat completions API. والنموذج يُختار تلقائيًا (الأحدث المناسب) أو تختاره أنت.
- خفيف على الحد المجاني: الكلمات الواضحة تُعرف دون سؤال، والفنانون يُسألون 20 إلى 30 معًا ومرة واحدة فقط، و«التالي» 15 أغنية بسؤال واحد، والإجابات أسطر قصيرة. وإن انشغل النموذج يُجرَّب بديل مرة واحدة، ثم يتوقف مؤقتًا وتكمل نقاط RaM وحدها.
- لا يُرسل إلا أسماء الأغاني والفنانين، والمفتاح محفوظ مشفّرًا.

**الكلمات**
- كلمات متزامنة من LRCLIB وNetEase وKuGou معًا، ثم Genius وYouTube Music، مع زر لكل مصدر.
- الكلمات اليابانية مكتوبة بالحروف اللاتينية (روماجي) ومعها ترجمة إنجليزية تحت كل سطر.
- كلمات عائمة: سطر يبقى فوق كل النوافذ على الحاسوب، وكبسولة قابلة للسحب على الهاتف.

**الصوت**
- **الدمج الذكي (Smart Automix)**: تنتقل الأغاني كأنها مزيج من منسّق موسيقى. يبدأ الانتقال حين تخفت الأغنية، على الإيقاع، مع إزالة الجهير من الأغنية الخارجة ومطابقة السرعات المتقاربة.
- تداخل الأغاني، وتخطي الصمت، ومعادل صوت بخمسة نطاقات، وتوحيد مستوى الصوت، والتحكم بالسرعة وطبقة الصوت كلٌّ على حدة (عادي وNightcore وSlowed)، مع زر للسرعة بجانب زر الإعجاب.
- تكرار القائمة كلها أو أغنية واحدة، ومؤقت للنوم، ومنبّه.
- يشغّل الأغاني كما يرسلها YouTube (بصيغة Opus أولًا، وهي أفضل ما يقدّمه) دون إعادة ترميز.

**المظهر**
- خمس واجهات على الحاسوب (Dusk وNoir وFlow وTop وSide)، و**ثمانية ثيمات لونية**: OLED Black وFrosted Glass وTactical Beige وStellar Neon وLo-Fi Rain وAqua Glass وManga Ink وAshen Remorse. وعلى الهاتف ستة منها (كلها عدا Tactical Beige وManga Ink).
- **Liquid Glass** (الحاسوب والهاتف): زجاج شفاف ملوّن بلون الغلاف، بحافة لامعة، فوق الغلاف المضبّب؛ على اللوحات فقط أو في كل مكان. على ويندوز 11 يعمل مع زجاج Acrylic من ويندوز نفسه، وعلى الهاتف الضبابية حقيقية في أندرويد 12 وأحدث.
- **RyM Material** على الهاتف: ألوان Material You من خلفية الشاشة أو غلاف الأغنية أو لون تختاره؛ فاتح أو داكن أو مثل الهاتف؛ هادئ أو حيوي أو رمادي، وأسود خالص.
- **RyM Expressive** على الهاتف: ألوان RyM Material بأشكال أكثر استدارة وجرأة: شريط تبويبات عائم، وآخر الأغاني كحبات ملوّنة وأسبوع من الاستماع في الرئيسية، ومشغّل بألوان الغلاف وأزرار كبيرة مدوّرة.
- **الشفق السائل (Liquid Aurora)**: تتوهج ألوان الغلاف الأربعة الرئيسية خلف الواجهة وتنبض مع الجهير.
- **الأسطوانة**: يدور الغلاف كأسطوانة، أسرع مع Nightcore وأبطأ مع Slowed.
- زجاج ضبابي فوق الغلاف، وإطارات متوهجة بلون الغلاف.
- **نافذة شفافة على ويندوز**: Mica أو Acrylic أو «شفاف بدون بلر»، بمقدار تحدّده، وبلر للخلفية تتحكم به، و**زجاج صافي** بدون ألوان الأغنية. ما دام بلر الخلفية يعمل، لا يظهر RyM في لقطات الشاشة وتسجيلها.
- **الحركات**: الكلمات و«التالي» تظهر بنعومة، وصفحة التشغيل تكبر من شريط المشغّل.
- **التحكم بالكيبورد**: `Tab` للوصول إلى شريط الوقت أو الصوت، والأسهم لتحريكه.
- تنتقل الثيمات كملفات `.json`: صدّر ثيمًا من الحاسوب واستورده في الهاتف، أو العكس.
- العربية والإنجليزية: عربية عصرية مختصرة، وجمع عربي صحيح، وأرقام 0-9، والواجهة من اليمين إلى اليسار مع بقاء شريط التقدّم والوقت وأزرار التشغيل من اليسار إلى اليمين. وعلى ويندوز يتبع شريط العنوان الوضع الفاتح أو الداكن للنظام.

**بين أجهزتك**
- **الموسيقى المتصلة (Seamless Music)**: افتح RyM على الهاتف فيأخذ الأغنية التي تعمل على الحاسوب من الثانية نفسها، والعكس صحيح (على شبكة Wi-Fi نفسها والحساب نفسه).

**البحث عن الأغاني: محرّك RyM أولًا**
- يأتي البحث والراديو والمزيجات من محرّك RyM المدمج (InnerTube)، على الحاسوب والهاتف. ولا يحمل الهاتف Python.
- على الحاسوب يقوم [ytmusicapi](https://github.com/sigma67/ytmusicapi) مقامه إن فشل المحرّك المدمج، دون أن يقطع استماعك (يحتاج إلى Python).
- **الإعدادات ← الشبكة والمحرك:**
  - **باحث الأغاني:** تلقائي (المدمج، وytmusicapi حين يفشل)، أو ytmusicapi فقط، أو المدمج فقط.
  - **تحديث المحرك:** يحدّث yt-dlp وytmusicapi إلى أحدث نسخة ويمسح الإجابات المحفوظة.

**تسجيل دخولك يبقى لك**
- **ويندوز:** يُشفَّر تسجيل دخول Google بتقنية DPAPI ويرتبط بحساب ويندوز الخاص بك، فلا يُقرأ إن نُسخ إلى حاسوب آخر أو فُتح من حساب ويندوز آخر.
- **أندرويد:** يُشفَّر بمفتاح يحفظه Android Keystore ولا يغادر الهاتف أبدًا.
- **لينكس:** لا يقرأ الملف إلا مستخدمك.

**وأكثر**
- إحصاءات استماعك: الوقت هذا الشهر وإجمالًا، وأكثر الأغاني والفنانين.
- مشاركة الأغنية كصورة أو نسخ رابطها، وحالة Discord مع زرّي «شغّل هذه الأغنية» و«احصل على RyM»، وتسجيل الاستماع في Last.fm.
- إغلاق النافذة يُبقي الموسيقى تعمل من شريط المهام بجانب الساعة، أو يغلق البرنامج، بحسب اختيارك.
- إضافات: مشغّل الفيديو والمحمّل، وتحويل Spotify إلى YouTube Music، وSoundCloud. والتشغيل عبر VLC اختياري.
- تُحفظ التنزيلات في `Music\RymPlayer`، ويُفحص وجود التحديثات من داخل البرنامج.
- **صوت فقط من رابط** (مع إضافة الفيديو).

### مشاكل معروفة

- **RyM Slint (الحاسوب): التمرير غير سلس.** تحريك القوائم للأعلى أو للأسفل، بالسحب أو بعجلة الماوس، يتقطّع. العمل جارٍ على إصلاحه.

### التنزيل والتشغيل

نزّل الملفات من [صفحة الإصدارات](../../releases/latest):

| الملف | الاستخدام |
|---|---|
| `RyM-Slint.exe` | ويندوز: شغّله مباشرة (ملف واحد) |
| `RyM.exe` | ويندوز: نسخة الطرفية (في Windows Terminal) |
| `RyM-Android-<الإصدار>.apk` | أندرويد: ثبّته على الهاتف |
| `RyM-Slint-x86_64.AppImage` | لينكس: RyM Slint، تطبيق النوافذ نفسه الذي على ويندوز (`chmod +x` ثم شغّله) |
| `RyM-x86_64.AppImage` | لينكس: RyM GTK (نفّذ `chmod +x RyM-x86_64.AppImage` ثم شغّله) |
| `RyM-linux-x86_64.tar.gz` | لينكس: البرامج نفسها دون تغليف، على GTK 4 الموجودة في النظام (اقرأ ملف README.txt بداخله، و`./install-deps.sh` يثبّت WebKitGTK والباقي) |
| `RyM-x86_64.rpm` | Fedora وNobara وopenSUSE: `sudo dnf install ./RyM-x86_64.rpm` |
| `RyM-x86_64.pkg.tar.zst` | Arch وCachyOS وManjaro: `sudo pacman -U RyM-x86_64.pkg.tar.zst` |
| `RyM-x86_64.deb` | Ubuntu 24.04 فأحدث، وDebian 13 فأحدث، وMint 22 فأحدث: `sudo apt install ./RyM-x86_64.deb` |

**حزم لينكس** (‎.rpm و‎.pkg.tar.zst و‎.deb) تثبّت المكتبات التي يحتاجها RyM وحدها، وتضع RyM وRyM GTK في قائمة التطبيقات، وتفتح روابط `rym://`، ويتحدّث RyM من نفس نوع الحزمة.

**لينكس:** يحتوي ملف AppImage على GTK 4 والخطوط اللازمة، ومنها الخط الياباني. ويحتاج إلى FUSE 2
(`libfuse2`، وإن لم يكن موجودًا فشغّله بالخيار `--appimage-extract-and-run`)، وإلى ALSA (مع
`pipewire-alsa` أو `pulseaudio-alsa`)، وإلى WebKitGTK 4.1 لنافذة تسجيل الدخول بحساب Google.
وتعمل أزرار الوسائط عبر MPRIS.

**RyM Engine REV2:** الملف `RyM-Engine-REV2.exe` في [صفحة الإصدار](../../releases/latest) مشغّل تجريبي لويندوز يرسمه محرّكنا الجديد (زجاج سائل، وانكسار سطح المكتب خلف النافذة، ومطر على الزجاج). وهو يستعمل بيانات RyM نفسها، فانسخ المجلد `%LOCALAPPDATA%\RymPlayer\data` قبل تجربته ولا تشغّلهما معًا. وهو يرتبط بالهاتف ويحدّث نفسه. الكود: [rym-engine](https://github.com/LuJhOn67/rym-engine).

**اختياري:** أداة [yt-dlp](https://github.com/yt-dlp/yt-dlp) (`pip install -U yt-dlp` مع Node.js)
لإضافة الفيديو، وكبديل حين يرفض YouTube إرسال الأغنية. ووجود [Python](https://www.python.org)
على الحاسوب يتيح لـ RyM استخدام ytmusicapi كبديل.

</div>

---

## Note · ملاحظة

RyM is an unofficial client and isn't affiliated with Google or YouTube. It uses YouTube Music's
internal API, which can change without notice. Use it with your own account, for personal listening.

<div dir="rtl">

RyM برنامج غير رسمي، ولا علاقة له بـ Google أو YouTube. يستخدم الواجهة البرمجية الداخلية لـ
YouTube Music، وقد تتغير دون إشعار. استخدمه بحسابك الشخصي وللاستماع الشخصي فقط.

</div>

## Design · التصميم

Some of RyM's looks were inspired by these designs. RyM's code, name, logo and icons are its own:
no code or logos were taken from them.

- **The RyM Slint window** (the RyM Dusk and RyM Mist themes): **"MUSIFY - Music Player Interface"**, a design from the Figma Community.
- **RyM Expressive** (phone and PC): screenshots of **PixelMusic**, and Google's **Material 3 Expressive**.
- **RyM Material** (phone): Google's **Material You** colors.
- **Liquid Glass** (PC and phone): Apple's **Liquid Glass** look.

<div dir="rtl">

بعض مظاهر RyM مستوحاة من التصاميم التالية. كود RyM واسمه وشعاره وأيقوناته خاصة به، ولم يُؤخذ منها أي كود أو شعار.

- **نافذة RyM Slint** (ثيما RyM Dusk وRyM Mist): تصميم **«MUSIFY - Music Player Interface»** من مجتمع Figma.
- **RyM Expressive** (الهاتف والحاسوب): صور تطبيق **PixelMusic**، وتصميم **Material 3 Expressive** من Google.
- **RyM Material** (الهاتف): ألوان **Material You** من Google.
- **Liquid Glass** (الحاسوب والهاتف): مظهر **Liquid Glass** من Apple.

</div>

## License

- **RyM's own code:** MIT ([LICENSE](LICENSE)).
- **The Android app:** GPL-3.0 as a whole ([LICENSES/GPL-3.0.txt](LICENSES/GPL-3.0.txt)), because it includes NewPipe Extractor.
- **Fonts, icons, Slint, SponsorBlock and the other libraries:** each keeps its own license, listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

<div dir="rtl">

**الرخصة:**
- **كود RyM نفسه:** MIT.
- **تطبيق الأندرويد:** يُوزَّع كاملًا تحت GPL-3.0، لأنه يحتوي NewPipe Extractor.
- **الخطوط والأيقونات وSlint وSponsorBlock وباقي المكتبات:** كل منها برخصته، ومذكورة كلها في THIRD_PARTY_NOTICES.md.

</div>
