# RyM Engine

مشغّل ريم المرسوم بمحرّكنا. مكتبة المحرك نفسها (الرسم والزجاج) بريبو [rym-engine](https://github.com/LuJhOn67/rym-engine).
RyM's player drawn by our own engine. The renderer itself is in [rym-engine](https://github.com/LuJhOn67/rym-engine).

**العربي أولاً، والإنكليزي تحت.**

## شنو هو

محرك رسم خاص بـ RyM، مكتوب بـ Rust فوق wgpu (DirectX 12 بويندوز، وVulkan إذا تريد). يرسم زجاج سائل حقيقي: يحني ويبلّر اللي وراه، ويّا نص عربي وإنكليزي. هسه هو تجريبي: ينزل ويا [إصدارات RyM](https://github.com/LuJhOn67/RyM/releases) باسم `RyM-Engine-REV2.exe` (ويندوز).

## شنو يسوي هسه

- **زجاج حقيقي:**
  - الحواف تحني الصورة اللي وراها.
  - تشتيت ألوان خفيف بالحافة.
  - حافة لامعة، وظل ناعم، وضوء يتبع الماوس.
- **زجاج فوق زجاج:** أزرار التشغيل طبقة زجاج ثانية، تكسر زجاج الشريط اللي تحتها.
- **قطرات تلتحم:** اسحب اللوحة وقرّبها من الشريط، يندمجن مثل قطرتين.
- **حركة نابض (spring):** الأزرار تنتفخ تحت الماوس بارتداد خفيف.
- **نص عربي صحيح:** الحروف متصلة واتجاهه من اليمين لليسار، عن طريق cosmic-text.
- **أغانيك الحقيقية:** آخر 100 أغنية سمعتها بـ RyM، بنفس محرك الصوت والكاش مال RyM. الأغنية تشتغل بضغطة على اسمها، والغلاف يصير الخلفية.
- **الصفحة الرئيسية (بستايل expressive بس):** تحية حسب الوقت، وبطاقة "هذا الأسبوع" (7 أعمدة بساعات كل يوم، واليوم الحالي بلون أغمق)، وبطاقة السنة، وصفوف بطاقات بغلافات: القادم (الأغنية الشغالة وبعدها قائمة الانتظار)، وأكثر أغانيك هذا الشهر، وأكثر فنانيك (دوائر بأول حرف من الاسم)، وارجع استمع، واختيارات الذكاء الاصطناعي. الضغط على أغنية يشغّلها وبقية الصف تصير قائمتها، والضغط على فنان يفتح بحثاً باسمه. البيانات من إحصائيات RyM، والمحرك صار يسجّل اللي تسمعه بنفس الملفات، فالأرقام تتحدث وإنت تسمع بيه. الستايلات الثانية ما بيها هالصفحة.
- **أربع صفحات بتبويبات فوق:** الأغاني (مع فتح صفحات الفنان والألبوم والقوائم والمكسات وزر رجوع)، ويشتغل هسه (الغلاف واسم الأغنية وأزرار الإعجاب/الخلط/التكرار/التنزيل/الفنان/الألبوم وشريط تقديم تفاعلي والكلمات المتزامنة)، والانتظار (تشيل منها أغاني)، والإعدادات (تسجيل الدخول/الخروج، سرعة التشغيل وNightcore/Slowed، معادل EQ وReverb، والستايل وسلايدرات الزجاج). الصفحة الجديدة تنزلق وتظهر بحركة نابض.
- **عناصر واجهة خاصة بالمحرك:** أزرار، وسلايدرات، وحقل كتابة (مع تحريك المؤشر والتحديد والنسخ والقص واللصق)، وقوائم منبثقة (كليك يمين على أي أغنية)، والحروف من صورة وحدة (glyph atlas). محتوى الصفحات ينرسم تحت الزجاج، فالزجاج يحنيه.
- **التنقل بالكيبورد:** الأسهم وPageUp/PageDown وEnter للتنقل وتشغيل الأغاني، Space للتشغيل/الإيقاف، `Ctrl+F` للبحث، و`Ctrl+1..4` للتبديل بين الصفحات (بستايل expressive تصير `Ctrl+1..5`، لأن الرئيسية تنضاف أول صفحة؛ وبستايل liquid glass هي `Ctrl+1..4`: الرئيسية، الكلمات، المكتبة، الإعدادات).
- **قارئ الشاشة (Accessibility):** شجرة واجهة متكاملة عبر AccessKit (تشتغل ويّا Windows Narrator وNVDA) بدون أي كلفة إذا ماكو قارئ شاشة شغال.
- **تغيير حجم ناعم:** وقت سحب حافة النافذة يمطّ الإطار بدون إعادة بناء swapchain بكل حركة، ويعيد البناء مرة وحدة بدقة كاملة بعد 120ms من التوقف.
- **بديل رسم بالمعالج:** إذا ماكو كرت يدعم DirectX 12 أو Vulkan، يرجع تلقائياً للرسم بالمعالج (مثل Microsoft WARP بويندوز).
- **ربط كامل بويندوز:** أزرار شريط المهام (`ITaskbarList3` — سابق/تشغيل/تالي) + شريط تقدم على أيقونة البرنامج + شريط عنوان داكن + خيار "زجاج على سطح المكتب" (Windows Acrylic backdrop).
- **وضع الودجت المصغّر والشاشة الكاملة:** `Ctrl+M` يحوّل البرنامج لودجت مصغّر عائم فوق كل النوافذ (`420x136`) مع الغلاف والتحكم وشريط التقديم، و`F11` للشاشة الكاملة.
- **راديو ذكي، Discord RPC، Last.fm، روماجي، ومؤقت نوم:** بدء راديو من أي أغنية (أو تلقائياً بنهاية القائمة)، Discord RPC، Last.fm Scrobbling، روماجي تلقائي للكلمات اليابانية، تعديل توقيت الكلمات (`[` / `]`)، مؤقت نوم (`15/30/60` دقيقة)، ومزامنة حية مع `config.json` مال RyM.
- **قائمة الانتظار:** كليك يمين على أغنية يحطها بعد الحالية، و"التالي" يشغّل من القائمة أول.
- **قوائم بأي طول:** ترسم الصفوف الظاهرة بس، فماكو حد لعدد الأغاني.
- **يتذكر حجم النافذة** من آخر مرة تسكّرت.
- **الكلمات المتزامنة:** السطر الحالي واللي بعده على اللوحة الزجاجية.
- **البحث:** اكتب بأي مكان واضغط Enter. النتائج تصير القائمة، وأول نتيجة تشتغل.
- **الصوت والمعادل:** ياخذهن من إعدادات RyM.
- **خمس ستايلات:** زجاج سائل، وزجاج مثلج (بلر بدون انحناء)، ومصمت، ومصمت بلون الغلاف، وexpressive (مثل ثيم Expressive بـ RyM: ألوان Material 3 من الغلاف، وزوايا مدوّرة، وتحديد بشكل حبة). تتبدل بـ Tab.
- **رفوف المكتبة:** آخر ما سمعت، والمعجبة، والرئيسية، وقوائمي، والتنزيلات (الأوفلاين من `Music\RymPlayer`)، و**اختيارات AI** (`rymplayer::ai::picks`). الرئيسية وقوائمي والإعجابات تشتغل بتسجيل دخولك من داخل المحرك أو RyM.
- **لغتان (عربي / إنكليزي):** تبديل مباشر لكل الواجهة بين العربية والإنكليزية من الإعدادات (متزامن مع إعدادات RyM).
- **كاريوكي وفيديو:** إزالة صوت المغنّي بالوقت الحقيقي (`K` أو زر كاريوكي 🎤) + شريط تقدم كاريوكي متحرك خلف السطر المغنّى، ومشاهدة الفيديو بـ VLC أو المتصفح وتنزيل الفيديو (`🎬`).
- **ترتيب Expressive:** ويّا ستايل expressive يصير الشكل مثل RyM Expressive: لوحة جانبية بيها الصفحات والمكتبة بأيقونات، وبطاقة للصفحة بعنوان كبير، وشريط تشغيل عائم بالغلاف وأزرار Material، والغلاف كبير بصفحة "يشتغل هسه".
- **صور وأيقونات:** غلاف صغير بأول كل صف بالقائمة (ينزل بالخلفية بس للصفوف الظاهرة)، وأيقونات SVG مال RyM مرسومة بـ resvg.
- **قص:** الصفوف تنقص بنعومة على حافة القائمة والبطاقة، ما تطلع برّاها.
- **ثيم كملف:** `engine-theme.toml` بمجلد بيانات RyM. تعدّله وتحفظه، والنافذة تتغير خلال ثانية. وكلشي تغيّره بالماوس ينحفظ بيه، وبيه مكان اللوحة.
- **خفيف:**
  - ما يرسم إلا لما يتغير شي. ساكت ياخذ 0% من المعالج، ومصغّر هم 0%.
  - يرسم مرة وحدة بكل تحديث للشاشة.
  - وقت التشغيل يصحى بس لما خط التقدم يتحرك بكسل، أو يبدي سطر كلمات جديد، مو 10 مرات بالثانية.
  - تقريباً 150 ميغا رام على DirectX 12.

## التحكم

| الحركة | شنو تسوي |
|---|---|
| سحب اللوحة | تحريكها |
| ضغطة على أغنية | تشغيلها |
| كليك يمين على أغنية | يفتح قائمة منبثقة (تشغيل الآن، انتظار، إعجاب، صفحة الفنان، صفحة الألبوم، تنزيل، نسخ الاسم) |
| الأسهم فوق/تحت / PageUp / PageDown / Enter | تنقل بقائمة الأغاني وتشغيلها بالكيبورد |
| الأسهم يمين/يسار | تقديم أو ترجيع 5 ثواني |
| L / R / S / K | إعجاب / تبديل التكرار / الخلط / كاريوكي (إزالة الصوت) |
| [ / ] | تقديم أو تأخير توقيت الكلمات 0.5 ثانية |
| Ctrl + M / F11 | وضع الودجت المصغّر (فوق الكل) / شاشة كاملة |
| Space | تشغيل أو إيقاف (إذا ماكو حقل مفتوح) |
| Ctrl + F / Ctrl + 1..5 | تركيز البحث / التبديل بين الصفحات (5 بستايل expressive بس) |
| ⏮ ▶ ⏭ | رجوع، تشغيل أو إيقاف، التالي |
| العجلة | سكرول القائمة |
| Ctrl + العجلة | قوة البلر |
| Shift + العجلة | قوة الانكسار |
| Alt + العجلة | الصوت |
| كتابة ثم Enter | بحث (Esc يلغي) |
| Tab | يبدّل الستايل |

## الثيم

الملف `%LOCALAPPDATA%\RymPlayer\data\engine-theme.toml`:

```toml
style = "liquid glass"   # liquid glass, expressive
blur = 6                 # 0 لـ 40
bend = 34                # 0 لـ 120
dispersion = 0.08        # 0 لـ 0.5
panel_x = 420
panel_y = 140
```

الثيم بيانات بس، ما ينفذ أي كود. القيم الغلط تنترك، والأرقام تنحصر بحدودها.

## التشغيل

المحرك يستعمل مكتبة [RyM](https://github.com/LuJhOn67/RyM)، فلازم ريبو RyM يكون جنبه بنفس المجلد:

```
git clone https://github.com/LuJhOn67/RyM
cd RyM/engine-player
cargo build --release
target\release\rym-engine.exe [صورة]
```

| متغير | شنو يسوي |
|---|---|
| `WGPU_BACKEND=vulkan` | يرسم بـ Vulkan بدل DirectX 12 |
| `RYM_ENGINE_TRACE=1` | يطبع أوقات الرسم |
| `RYM_ENGINE_BENCH=1` | يقيس الإطارات بالثانية خمس ثواني ويطلع |
| `RYM_ENGINE_SOFTWARE=1` | يجبر الرسم بالمعالج (software adapter) |

## شكد خلصنا

الـ commits اللي بتاريخ 2026-12-19 كالت "100% تطابق" مع RyM، وهذا **ما انفحص ميزة ميزة**. اللي انفحص فعلاً بتاريخ 2026-12-19 (RTX 5080، ويندوز 11):

| انفحص | النتيجة |
|---|---|
| البناء والاختبارات | يبني بدون تحذيرات، و27 اختبار تنجح، وclippy نظيف |
| التشغيل | DirectX 12، تقريباً 190 ميغا رام، بدون أخطاء |
| شجرة قارئ الشاشة | 5 تبويبات (الرئيسية أولها)، والرفوف، وحقل البحث، وكل أغنية، وصفحتا الانتظار والإعدادات؛ والتشغيل والإيقاف يشتغلون من خلالها |
| الصفحة الرئيسية | تفتح أول شي، وبطاقاتها (تقريباً 40) مسمّاة من بيانات RyM الحقيقية، والضغط على بطاقة أغنية يشغّلها |
| تسجيل الاستماع | الدقائق تنكتب بـ `stats.json` والأغاني بـ `recently-played.json` (انقاسوا قبل وبعد) |
| المعالج وهو ساكت | 0.3% من نواة وحدة (تقريباً 14% أول 30 ثانية لما تنزل الأغلفة) |
| ملف الثيم | تعديله يحرّك النافذة خلال ثانية |

**ما انفحص بعد:** الشكل بالعين (ومنه الصفحة الرئيسية وأعمدة الأسبوع)، والصوت، والودجت المصغّر، والشاشة الكاملة، وDiscord، وLast.fm، والكاريوكي، والروماجي، ومؤقت النوم، وكرت ضعيف، وويندوز 10. المشاكل المفتوحة بـ [KNOWN_ISSUES.md](KNOWN_ISSUES.md).

## شنو الفايدة إذا صار عدنا محرك خاص بينا

1. **Liquid Glass حقيقي:** انكسار وتشتيت ألوان وقطرات تلتحم وزجاج فوق زجاج. Slint ما يسويها، وأقصى شي عنده بلر عادي.
2. **التحكم الكامل بالشكل والحركة:** كل بكسل مالتنا. أي تأثير تتخيله ينكتب بالشيدر، بدون ما ننتظر مكتبة ثانية تضيفه.
3. **أخف وأسرع:**
   - ما يرسم إلا لما يتغير شي.
   - المناطق اللي بعيدة عن الزجاج ما تنحسب.
   - كل إطار تقريباً 0.7 ملي ثانية على RTX 5080.
4. **ما نعتمد على تحديثات غيرنا:** فورك Slint لازم ينعاد نقله بكل تحديث. المحرك ملكنا.
5. **العربي أولاً:** نتحكم بطريقة رسم النص والاتجاه، بدون حلول مؤقتة.
6. **نفس المحرك لكل الأجهزة:** wgpu يشتغل على DirectX 12 وVulkan وMetal، يعني ويندوز ولينكس وماك. وبالمستقبل ممكن أندرويد.
7. **هوية خاصة بـ RyM:** شكل ما موجود بأي مشغل ثاني.

**الكلفة:**
- كل عنصر واجهة لازم ينكتب من الصفر، وهذا أسابيع شغل.
- ماكو قارئ شاشة (accessibility) جاهز. Slint يوفره، وهنا لازم نضيفه بنفسنا.
- حتى يكمل، RyM يبقى على Slint، والمحرك ينبني جنبه صفحة صفحة.

## الدعم المستقبلي: أندرويد

ما بدأنا بيه. الرسم (wgpu وwinit) والزجاج والنص العربي وقارئ الشاشة ينتقلون بدون تغيير كبير، والباقي لازم ينكتب من جديد:
- **اللمس:** سكرول بالسحب، وضغطة طويلة بدل كليك يمين، وبدون hover.
- **لوحة المفاتيح:** حقل البحث يحتاج IME مال أندرويد.
- **كود ويندوز:** `win.rs` وأزرار الميديا (souvlaki) يتبدلون بـ MediaSession وإشعار تشغيل بـ Kotlin عبر JNI.
- **التشغيل بالخلفية:** خدمة أمامية (foreground service).
- **الخطوط:** تحميل خطوط النظام من `/system/fonts`.
- **الأداء:** مستوى جودة أقل للزجاج والبلر على التلفونات الضعيفة.

قبلها نفصل كود ويندوز عن الرسم (تقريباً يومين). تطبيق RyM الحالي على أندرويد (Kotlin) يبقى لحد ما يكمل المحرك.

## المصادر

معادلات الزجاج (الانكسار بالحواف، وتشتيت الألوان، والدمج الناعم بين الأشكال) مستلهمة من [rust-glass](https://github.com/MasterKPG/rust-glass) (Apache-2.0 أو MIT).

---

# RyM Engine (English)

RyM's own renderer, in Rust on wgpu (DirectX 12 on Windows, Vulkan on request). It draws real liquid glass that bends and blurs whatever is behind it, with Arabic and English text. Experimental: it ships with [RyM's releases](https://github.com/LuJhOn67/RyM/releases) as `RyM-Engine-REV2.exe` (Windows).

## What it does now

- **Glass:**
  - Refraction at the edges, with slight color dispersion.
  - A lit rim, a soft shadow, and a light that follows the pointer.
- **Glass over glass:** the play buttons are a second glass layer over the bar.
- **Shapes that merge like drops:** the panel and the bar.
- **Spring motion** on the buttons.
- **Arabic shaping and right-to-left text** through cosmic-text.
- **Your songs:** RyM's last 100 songs, played through RyM's own stream, cache and audio player. A click on a song plays it, and its cover becomes the background.
- **Home page (expressive style only):** a greeting by the time of day, a "this week" card (7 bars of hours per day, today in a darker color), a year card, and rows of cover cards: Up next (the playing song, then the queue), your top songs this month, your top artists (circles with the first letter of the name), listen again, and AI picks. A click on a song plays it and the rest of its row becomes the queue; a click on an artist opens a search for the name. The numbers come from RyM's statistics, and the engine now records what you hear into the same files, so they update while you listen. The other styles don't have this page.
- **Four pages in tabs:** songs; now playing (the song big, lyrics around the current line); the queue (songs can be taken out); settings (style, and sliders for blur, bend and dispersion). A new page slides in on a spring.
- **Its own widgets:** buttons, sliders, a text field (with cursor movement, selection and clipboard copy/cut/paste), and popup context menus (right-click any song), with letters from a glyph atlas. Page content is drawn under the glass, so the glass bends it.
- **Keyboard navigation:** arrows, PageUp/PageDown and Enter to browse and play songs, Space to play/pause, `Ctrl+F` for search, and `Ctrl+1..4` for pages (`Ctrl+1..5` in the expressive style, where Home is the first page; in liquid glass `Ctrl+1..4` are Home, Lyrics, Browse and Settings).
- **Screen reader support:** Windows UI Automation accessibility tree via AccessKit (zero overhead when no screen reader is active).
- **Smooth resize:** stretches smoothly while dragging the window edge and reconfigures the swapchain once at native resolution 120 ms after settling.
- **Software fallback:** falls back to a CPU/software adapter (such as Microsoft WARP on Windows) when no hardware DirectX 12 or Vulkan adapter is available (`RYM_ENGINE_SOFTWARE=1` forces it).
- **Media keys** and Windows' media overlay: play, pause, next and previous, with the song's name and cover.
- **A queue:** right-click a song to play it next.
- **Lists of any length:** only the rows in sight are drawn.
- **Remembers the window's size** from the last time it closed.
- **Synced lyrics** on the glass panel.
- **Search:** type anywhere, then press Enter.
- **Sound settings:** RyM's volume, speed and EQ.
- **Liquid glass layout:** two floating glass capsules over the blurred cover: the top one has the pages (Listen Now suggestions, Lyrics, Browse, Settings) with a darker capsule that slides to the open page, and the bottom one is the player (buttons, a dark card with the cover, title, time, artist, `•••` menu and the seek line, then the lyrics, queue and volume buttons). Listen Now is the Home page on clear glass; the microphone button or the Lyrics tab shows huge synced lyrics with a soft glow. Not checked by eye yet, see KNOWN_ISSUES.
- **Two styles,** cycled with Tab: liquid glass and expressive (like RyM's Expressive theme: Material 3 colors from the cover, round corners, pill highlights). Over the desktop, expressive lets it show through; a colour theme paints liquid glass solid.
- **Library shelves:** recent, liked, home and my playlists. Home and playlists use your RyM sign-in.
- **Expressive layout:** with the expressive style the window looks like RyM Expressive: a side list with the pages and library (with icons), the page in a card with a big title, a floating player bar with the cover and Material buttons, and the cover big on now playing.
- **Pictures and icons:** a small cover at the start of each row (fetched in the background for rows in sight), and RyM's SVG icons drawn with resvg.
- **Clipping:** rows are cut at the list's and the card's edge instead of spilling out.
- **A theme file,** `engine-theme.toml` in RyM's data folder. Edit and save it, and the window follows within a second. Changes made with the mouse are saved to it, including where the panel was left.
- **Light:**
  - Draws only when something changes, so it uses 0% CPU when idle or minimized.
  - At most one frame per screen refresh.
  - While a song plays, it wakes only when the progress line moves a pixel or a lyrics line starts.
  - About 150 MB RAM on DirectX 12.

## Controls

Drag the panel. Click a song to play it, or right-click it to queue it. ⏮ ▶ ⏭ go back, play or pause, and skip.

| Input | Action |
|---|---|
| Wheel | Scroll the list |
| Ctrl + wheel | Blur |
| Shift + wheel | Bend |
| Alt + wheel | Volume |
| Type, then Enter | Search (Esc cancels) |
| Tab | Next style |

The theme file holds `style`, `blur`, `bend`, `dispersion`, `panel_x` and `panel_y`. It is data only: no code runs from it. Bad values are ignored, and numbers are clamped to their range.

## Build

[RyM](https://github.com/LuJhOn67/RyM) must be cloned next to this folder, because the engine uses its library.

```
git clone https://github.com/LuJhOn67/RyM
cd RyM/engine-player
cargo build --release
target\release\rym-engine.exe [picture]
```

| Variable | What it does |
|---|---|
| `WGPU_BACKEND=vulkan` | Draws with Vulkan |
| `RYM_ENGINE_TRACE=1` | Prints frame timings |
| `RYM_ENGINE_BENCH=1` | Measures frames per second for 5 seconds, then quits |
| `RYM_ENGINE_SOFTWARE=1` | Forces the software/CPU fallback adapter |

## Progress

The commits of 2026-12-19 claim "100% parity" with RyM. That was **not checked feature by feature**. What was checked on 2026-12-19 (RTX 5080, Windows 11):

| Checked | Result |
|---|---|
| Builds, tests | Builds with no warnings, 27 tests pass, clippy clean |
| Starts | DirectX 12, about 190 MB of RAM, no errors |
| Screen-reader tree | 5 tabs (Home first), the shelves, the search box, every song, and the Queue and Settings pages; play/pause works through it |
| Home page | Opens first; its cards (about 40) are named from real RyM data; a click on a song card plays it |
| Listening record | Minutes land in `stats.json` and songs in `recently-played.json` (measured before and after) |
| Idle CPU | 0.3% of one core (about 14% for the first 30 seconds while covers load) |
| Live theme file | Editing it moves the window within a second |

**Not checked yet:** how it looks (including the Home page and the week bars), the sound, the mini widget, fullscreen, Discord, Last.fm, karaoke, romaji, the sleep timer, a weak GPU, Windows 10. The open findings are in [KNOWN_ISSUES.md](KNOWN_ISSUES.md); fix those first, then go through every feature above by hand.

## Why our own engine

1. Real liquid glass, which Slint can't draw.
2. Full control over every pixel and every motion.
3. Lighter and faster: it draws only on change, skips pixels away from the glass, and takes about 0.7 ms per frame on an RTX 5080.
4. No fork to carry across every Slint release.
5. Arabic text handled our way.
6. One renderer for DirectX 12, Vulkan and Metal.
7. A look of RyM's own.

**The cost:**
- Every widget is written from scratch, which is weeks of work.
- No ready-made screen reader support.
- RyM stays on Slint while the engine grows page by page.

## Future: Android

Not started. The renderer (wgpu, winit), the glass, Arabic text and the screen reader carry over with little change. The rest must be written again:
- **Touch:** scroll by dragging, long-press instead of right-click, no hover.
- **Keyboard:** the search box needs Android's IME.
- **Windows code:** `win.rs` and the media keys (souvlaki) become a MediaSession and a playback notification in Kotlin through JNI.
- **Background playback:** a foreground service.
- **Fonts:** load system fonts from `/system/fonts`.
- **Speed:** a lower glass and blur quality on weak phones.

First we split the Windows code from the renderer (about two days). RyM's current Android app (Kotlin) stays until the engine is finished.

## Credits

The glass math (edge refraction, color dispersion, and the smooth merge between shapes) is inspired by [rust-glass](https://github.com/MasterKPG/rust-glass) (Apache-2.0 or MIT).

## الرخصة · License

MIT، شوف [LICENSE](../LICENSE). MIT, see [LICENSE](../LICENSE).
