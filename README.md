<p align="center"><img src="docs/screenshots/icon.png" width="128" alt="Lamha icon"></p>

<h1 align="center">لمحة · Lamha</h1>

<p align="center">برنامج خفيف لتصوير الشاشة وتعديل الصور على ويندوز، مكتوب بلغة Rust.<br>
A lightweight screen capture and image editor for Windows, written in Rust.</p>

---

## بالعربي

لمحة برنامج أصلي لويندوز 10 و11، حجم ملف التثبيت حوالي 2.5 ميجا. يعمل بجانب الساعة، والاختصارات تعمل من أي مكان. الواجهة بالعربي والإنجليزي، والكتابة العربية على الصور متصلة وصحيحة.

### المزايا

- **التصوير:** منطقة، أو الشاشة كاملة، أو نافذة، أو صفحة طويلة مع التمرير، أو تكرار آخر منطقة، أو بعد مهلة.
- **بعد اللقطة:** تحرير، أو حفظ مباشر، أو نسخ، أو أكثر من واحد معاً، مع حفظ تلقائي اختياري.
- **الرسم:** أسهم بأشكال كثيرة، وأشكال متنوعة، وقلم، وقلم تظليل، ونص عربي وإنجليزي، وترقيم تلقائي بأشكال مميزة.
- **الإخفاء والإبراز:** تمويه، وتشويش، وتسليط الضوء.
- **الصورة:** قص عادي، وقص بالزوايا مثل السكانر، وتدوير بأي زاوية، وحجم المساحة يدوياً، وتغيير الحجم، وإطار وظل، وعلامة مائية، وتعليق.
- **تحديد جزء من الصورة:** قص، أو نسخ، أو قطع، أو تحريك داخل الصورة.
- **صورة فوق صورة:** دمج، وقص الصورة المضافة، وشد زواياها بحرية لتطابق مكاناً في الخلفية.
- **مسح الألوان:** حتى 3 ألوان داخل منطقة تحددها، بدون ذكاء اصطناعي.
- **الحفظ:** PNG وJPG وPDF وBMP وWebP، وحفظ الكل، وقائمة آخر 10 ملفات.
- **التحديث:** يتحقق من وجود نسخة جديدة على GitHub عند التشغيل، ويحدّث نفسه بعد موافقتك بدون تحميل يدوي.
- **التخصيص:** شريط أدوات بعمود أو عمودين أو في الأعلى، وحجم الأيقونات، وإخفاء الأدوات، وقائمة الزر الأيمن، والوضع الفاتح والداكن.

### البناء

يُبنى من لينكس لويندوز بـ mingw:

```bash
rustup target add x86_64-pc-windows-gnu
sudo apt install mingw-w64 nsis
cargo build --release --target x86_64-pc-windows-gnu
```

الملف الناتج في `target/x86_64-pc-windows-gnu/release/lamha.exe`. لبناء ملف التثبيت انسخه إلى `dist/Lamha.exe` ثم:

```bash
cd installer && makensis installer.nsi
# ملف التثبيت يثبّت في Program Files لكل المستخدمين ويطلب صلاحية المسؤول / installs to Program Files for all users (asks for admin)
```

### Windows 7

```
rustup toolchain install nightly -c rust-src
cargo +nightly build --release -Z build-std=std,panic_unwind --target x86_64-win7-windows-gnu --no-default-features --features win7 --target-dir target-win7
cp target-win7/x86_64-win7-windows-gnu/release/lamha.exe dist/Lamha-Win7.exe
python3 tools/win7_fix_imports.py dist/Lamha-Win7.exe
cd installer && makensis -DWIN7 installer.nsi
```

Windows 7 releases use tags like `win7-v2.9.3` and files with `Win7` in the name; each build only updates from its own kind.


ويمكن تشغيله على لينكس للتجربة بـ `cargo run --release` (بدون التصوير ومفاتيح الاختصار).

### المطور

سعد محمود - مصر والبحرين

---

## English

Lamha is a native app for Windows 10 and 11, with an installer of about 2.5 MB. It sits next to the clock and its shortcuts work from anywhere. The interface is in Arabic and English, and Arabic text drawn on images is joined and ordered correctly.

### Features

- **Capture:** region, full screen, window, long pages by scrolling, repeat last region, or after a delay.
- **After a capture:** open in the editor, save straight away, copy, or any mix, with optional automatic saving.
- **Draw:** many arrow styles, shapes, pen, highlighter, Arabic and English text, auto numbering stamps.
- **Hide and highlight:** blur, pixelate, spotlight.
- **Image:** crop, corner crop (scanner style), rotate by any angle, canvas size by hand, resize, border and shadow, watermark, caption.
- **Select an area:** crop to it, copy, cut, or move it within the image.
- **Picture on top:** merge images, crop the added picture, and stretch its four corners to fit a spot in the background.
- **Remove colours:** up to 3 colours inside an area you choose, with no AI.
- **Save:** PNG, JPG, PDF, BMP and WebP, save all, and the last 10 files.
- **Updates:** checks GitHub for a new version when it starts, and updates itself after you agree, with no manual download.
- **Customise:** tool bar as one or two columns or along the top, icon size, hidden tools, right-click tools menu, light and dark themes.

### Build

Cross-compiled from Linux with mingw:

```bash
rustup target add x86_64-pc-windows-gnu
sudo apt install mingw-w64 nsis
cargo build --release --target x86_64-pc-windows-gnu
```

The program is `target/x86_64-pc-windows-gnu/release/lamha.exe`. For the installer, copy it to `dist/Lamha.exe`, then:

```bash
cd installer && makensis installer.nsi
```

`cargo run --release` also starts the editor on Linux for testing (without capture or global shortcuts).

### Developer

Saad Mahmoud · Egypt & Bahrain

---

## Screenshots

| | |
|---|---|
| ![Right-click tools menu](docs/screenshots/right-click-menu.png) | ![Settings](docs/screenshots/settings.png) |
| ![Rotate the image](docs/screenshots/rotate.png) | ![Stretch the corners of a picture on top](docs/screenshots/stretch-corners.png) |
| ![Move a selected area](docs/screenshots/select-area.png) | ![Tool bar at the top and side](docs/screenshots/toolbar.png) |
