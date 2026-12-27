# تسليم الشغل لـ Claude على لينكس (2026-12-27)

شغل تحسين RyM وRyM Engine انتقل من ويندوز إلى لينكس. هذا الملف يكفي حتى تكمل بدون المحادثة القديمة. يتمسح قبل الدمج بـ `main`.

## قواعد المستخدم

- احچي وياه **بالعربي العراقي البسيط** بكل رسالة. الإنكليزي بس للأكواد وأسماء الملفات والأوامر ورسائل الـ commit.
- لا `push` ولا دمج ولا إصدار إلا إذا طلب.
- المستودعين **عامّين**: ماكو مسارات محلية أو تفاصيل جهاز أو معلومات حساب بأي commit أو ملف. ماكو `git add -A`.
- لا تلمس بياناته الحقيقية بالتجارب، ولا تسد برامجه المفتوحة، ولا تاخذ لقطات شاشة بدون ما تسأل.
- راجع `git diff --cached` قبل كل commit. commits صغيرة ومنطقية.
- لا تقلل جودة الصوت أو الرسم، ولا تحذف ميزة، ولا تغير تصميم الزجاج.
- لا تخترع أرقام أداء. قِس قبل وبعد.

## وين الكود

```bash
git clone -b perf/rym-optimization https://github.com/LuJhOn67/RyM.git
git clone -b perf/rym-optimization https://github.com/LuJhOn67/rym-engine.git
```

خلي المجلدين جنب بعض. المشغّل بـ `RyM/engine-player`، ويسحب المحرك من گت هب بالـ rev المكتوب بـ `engine-player/Cargo.toml` (`ab34e99`).

**مهم:** هذا الفرع مبني على نسخة ويندوز، وما بيه نقل لينكس (الحافظة، قراءة الرام، البلور). نقل لينكس سواه Codex بفروع منفصلة (`linux-native` و`cachyos-integrated` و`hyprland-preview`) **ما مرفوعة على گت هب** لحد كتابة هذا الملف. اسأل المستخدم عنها قبل ما تعيد أي شي منها.

## الي انجز

| المستودع | commit | شنو |
|---|---|---|
| rym-engine | `ab34e99` | إعادة استعمال طبقات الزجاج الثابتة (`behind_cached`). `Glass::behind` صار `&mut self`. قياس `bench_frames` |
| RyM | `fce1382`، `c74069e` | راديو RaM Points ما يرجع القائمة غير المرتبة، ويا اختبار |
| RyM | `13e31d8` | توحيد كتابة العربي (همزات، تشكيل، ی/ک، أرقام) بالبحث والتصنيف والسجل |
| RyM | `f51e760` | نتيجة بحث قديمة متأخرة تنهمل |
| RyM | `01e681f`، `c4777f6` | المشغّل يستعمل كاش الزجاج، وتحديث rev المحرك |
| RyM | `d4f669c` | المكتبة المحلية تفتح بس الملفات الجديدة أو المعدلة (`library-v1.json`) |
| RyM | `3f3dd11` | عميل الزائر يبقى ساعة، بدل ما ينبني بكل بحث |
| RyM | آخر commits بالفرع | تصليحات مراجعة: ملف ما انقرا ما ينحفظ بالفهرس؛ الراديو ما يمسح القائمة إذا ماكو شي مناسب؛ العميل المخزّن ينمسح إذا فشل البحث؛ سجل البحث ما يتكرر بإملاءين |

### القياسات (على ويندوز، release)

| شنو | قبل | بعد | ملاحظة |
|---|---|---|---|
| فتح مكتبة 10,000 ملف اصطناعي | 294ms | 49ms | كاش القرص دافي؛ البارد ما انقاس. `bench_scan` |
| بحث بدون تسجيل دخول | ~1250ms | ~450ms | من ثاني بحث؛ 4 مرات لكل حالة. `bench_guest_search` |
| إطار 2560x1440، ماكو تغيير | 0.216ms | 0.099ms | مشهد تجريبي، مو المشغّل الحقيقي. `bench_frames` |
| إطار، الماوس يتحرك | 0.216ms | 0.189ms | |
| إطار، أغنية تشتغل | 0.216ms | 0.216ms | ماكو فرق |

### الفحص (على ويندوز)

المكتبة 237 اختبار نجحوا (واحد منهم خاص بويندوز)، المحرك 56، المشغّل 125. `clippy -D warnings` نظيف للمكتبة (`--lib`) والمحرك والمشغّل. **ولا شي منها انبنى أو انجرب على لينكس بهذا الفرع.**

## الأوامر (من مجلد `RyM`)

```bash
cargo test --release --lib --no-default-features --target-dir target
cargo test --release --manifest-path engine-player/Cargo.toml --target-dir target
cargo clippy --release --lib --no-default-features --target-dir target -- -D warnings

# المشغّل ويه محرك محلي معدّل (بعدها رجّع engine-player/Cargo.lock)
cargo test --release --manifest-path engine-player/Cargo.toml --target-dir target \
  --config "patch.\"https://github.com/LuJhOn67/rym-engine\".rym-engine.path=\"$PWD/../rym-engine/engine\""
```

حزم البناء على أوبونتو (من `.github/workflows/build.yml`): `pkg-config cmake file libasound2-dev libssl-dev libgtk-3-dev libwebkit2gtk-4.1-dev libxdo-dev libgtk-4-dev libxkbcommon-dev libxkbcommon-x11-0 libxcb-xkb1 libwayland-dev libx11-dev libxcursor-dev libxrandr-dev libxi-dev libfontconfig1-dev libfreetype-dev`. على CachyOS/Arch دوّر على ما يقابلها. `.cargo/config.toml` يأشّر على CMake مال ويندوز، فخلي `CMAKE=cmake`.

- `rustfmt` ما ينستعمل (الكود الأصلي ما يتبعه).
- `clippy --all-targets` للمكتبة يطلع أخطاء قديمة بكود الاختبارات (`arriving.rs`، `outcomes.rs`، `ram_points.rs`).
- للـ commit استعمل نفس هوية الـ commits السابقة (بريد `noreply`).

## تجربة معزولة على لينكس

على لينكس البيانات والكاش وملف تسجيل الدخول كلها تحت `$XDG_DATA_HOME/rymplayer`، فتكدر تشغّل المشغّل بدون ما تلمس بيانات المستخدم:

```bash
XDG_DATA_HOME="$(mktemp -d)" XDG_CONFIG_HOME="$(mktemp -d)" cargo run --release --manifest-path engine-player/Cargo.toml --target-dir target
```

تأكد بنفسك إن ماكو شي انكتب برّه المجلد المؤقت (مثلاً مجلد الأغاني، وتكامل النظام). هذا ما انجرب.

## المتبقي

**فحص يدوي ما صار:** صورة قديمة تبقى على الشاشة بعد تغيير الأغنية أو الصفحة (بسبب الكاش)؛ وصول نتيجة بحث قديمة بعد الأحدث؛ الراديو من أغنية قرآن أو لطمية.

**أفكار مفحوصة وما انتنفذت:**

- `Api::with_cookie` (المسجّل دخول) يحمّل صفحة يوتيوب ميوزك كل مرة. نفس حل عميل الزائر ينفع بمفتاح الكوكي، بس يحتاج تجربة بحساب حقيقي.
- دوس "التالي" والتحميل المسبق بعده شغال يبدي تنزيل ثاني لنفس الأغنية. الإصلاح يحتاج سجل للتنزيلات الجارية.

**قرارات للمستخدم:** بحث المشغّل يطلع أغاني بس (إضافة فيديوهات يوتيوب تأخّر لحد 8 ثواني بالأخطاء الإملائية). وفنان اسمه Sheikh أو "الشيخ إمام" ينحسب قرآن، و"Not this kind" تصلحها.

**من التكليف الأصلي بعده ما انعمل:** قياسات المرحلة 0 (تشغيل بارد ودافي، CPU/RAM/VRAM، وقت أول صوت)، تحسين البلور والمطر، مسار الصوت، فهرس SQLite والمراقبة إذا القياس يبررها، ميزانية كاش الأغلفة، حلقة الـ 100ms، وقت بدء التشغيل، تطوير RaM Points (ذوق متعدد المدى، تنويع، "لماذا هذه الأغنية")، البحث التقريبي والمحلي الفوري، وملفات التوثيق (`OPTIMIZATION_PLAN.md`، `PERFORMANCE_BASELINE.md`، `PERFORMANCE_RESULTS.md`، `BENCHMARKS.md` والباقي).
