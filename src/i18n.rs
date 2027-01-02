//! Interface language (English / Arabic) and Arabic shaping for the egui interface.
//! egui draws text left to right without joining letters, so Arabic strings are turned into
//! their joined presentation forms and put into visual order before they are drawn.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};
use unicode_bidi::{BidiInfo, Level};

static LANG: AtomicU8 = AtomicU8::new(0);

pub fn set_lang(code: &str) { LANG.store(if code == "ar" { 1 } else { 0 }, Ordering::SeqCst); }
pub fn is_ar() -> bool { LANG.load(Ordering::SeqCst) == 1 }
/// right-to-left interface
pub fn rtl() -> bool { is_ar() }

/// Translate a fixed interface string, ready to draw
pub fn tr(s: &'static str) -> &'static str {
    if !is_ar() { return s; }
    static CACHE: OnceLock<Mutex<HashMap<&'static str, &'static str>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(v) = cache.lock().unwrap().get(s) { return v; }
    let out: &'static str = match ar_table().get(s) { Some(a) => Box::leak(vis(a).into_boxed_str()), None => s };
    cache.lock().unwrap().insert(s, out);
    out
}
/// Translate a template with {} placeholders (filled in order), ready to draw
pub fn trf(s: &'static str, args: &[&dyn std::fmt::Display]) -> String {
    let t: &str = if is_ar() { ar_table().get(s).copied().unwrap_or(s) } else { s };
    let mut out = String::new();
    let mut it = args.iter();
    let mut rest = t;
    while let Some(i) = rest.find("{}") {
        out.push_str(&rest[..i]);
        if let Some(a) = it.next() { out.push_str(&a.to_string()); }
        rest = &rest[i + 2..];
    }
    out.push_str(rest);
    vis(&out)
}
/// Translate without shaping (text that goes into a native dialog or a file)
pub fn raw(s: &'static str) -> &'static str { if is_ar() { ar_table().get(s).copied().unwrap_or(s) } else { s } }

fn has_rtl(s: &str) -> bool { s.chars().any(|c| matches!(c as u32, 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF)) }

/// Shape Arabic and put text in visual (left to right) order for drawing
pub fn vis(s: &str) -> String {
    if !has_rtl(s) { return s.to_string(); }
    s.split('\n').map(vis_line).collect::<Vec<_>>().join("\n")
}
fn vis_line(s: &str) -> String {
    let shaped = shape(s);
    let base = if is_ar() || first_strong_rtl(s) { Some(Level::rtl()) } else { Some(Level::ltr()) };
    let bidi = BidiInfo::new(&shaped, base);
    let Some(para) = bidi.paragraphs.first() else { return shaped };
    let line = para.range.clone();
    let (levels, runs) = bidi.visual_runs(para, line);
    let mut out = String::new();
    for r in runs {
        let seg = &shaped[r.clone()];
        if levels[r.start].is_rtl() { for c in seg.chars().rev() { out.push(mirror(c)); } } else { out.push_str(seg); }
    }
    out
}
fn first_strong_rtl(s: &str) -> bool {
    for c in s.chars() { if c.is_alphabetic() { return has_rtl(&c.to_string()); } }
    false
}
fn mirror(c: char) -> char {
    match c { '(' => ')', ')' => '(', '[' => ']', ']' => '[', '{' => '}', '}' => '{', '<' => '>', '>' => '<', '«' => '»', '»' => '«', _ => c }
}

// ------------------------------------------------------------------ contextual forms
#[derive(Clone, Copy, PartialEq)]
enum J { D, R, U, C, T }
/// (isolated, final, initial, medial); 0 = no such form
fn forms(c: char) -> Option<(J, [u32; 4])> {
    let u = c as u32;
    let d = |b: u32| Some((J::D, [b, b + 1, b + 2, b + 3]));
    let r = |b: u32| Some((J::R, [b, b + 1, 0, 0]));
    match u {
        0x0621 => Some((J::U, [0xFE80, 0, 0, 0])),
        0x0622 => r(0xFE81), 0x0623 => r(0xFE83), 0x0624 => r(0xFE85), 0x0625 => r(0xFE87),
        0x0626 => d(0xFE89), 0x0627 => r(0xFE8D), 0x0628 => d(0xFE8F), 0x0629 => r(0xFE93),
        0x062A => d(0xFE95), 0x062B => d(0xFE99), 0x062C => d(0xFE9D), 0x062D => d(0xFEA1), 0x062E => d(0xFEA5),
        0x062F => r(0xFEA9), 0x0630 => r(0xFEAB), 0x0631 => r(0xFEAD), 0x0632 => r(0xFEAF),
        0x0633 => d(0xFEB1), 0x0634 => d(0xFEB5), 0x0635 => d(0xFEB9), 0x0636 => d(0xFEBD), 0x0637 => d(0xFEC1),
        0x0638 => d(0xFEC5), 0x0639 => d(0xFEC9), 0x063A => d(0xFECD),
        0x0640 => Some((J::C, [0x0640; 4])),
        0x0641 => d(0xFED1), 0x0642 => d(0xFED5), 0x0643 => d(0xFED9), 0x0644 => d(0xFEDD), 0x0645 => d(0xFEE1),
        0x0646 => d(0xFEE5), 0x0647 => d(0xFEE9), 0x0648 => r(0xFEED), 0x0649 => r(0xFEEF), 0x064A => d(0xFEF1),
        0x0671 => r(0xFB50), 0x067E => d(0xFB56), 0x0686 => d(0xFB7A), 0x0698 => r(0xFB8A), 0x06A4 => d(0xFB6A),
        0x06A9 => d(0xFB8E), 0x06AF => d(0xFB92), 0x06CC => d(0xFBFC),
        0x064B..=0x065F | 0x0670 => Some((J::T, [u, u, u, u])),
        _ => None,
    }
}
fn shape(s: &str) -> String {
    let cs: Vec<char> = s.chars().collect();
    let info: Vec<Option<(J, [u32; 4])>> = cs.iter().map(|c| forms(*c)).collect();
    let jt = |i: usize| info[i].map(|f| f.0).unwrap_or(J::U);
    let prev_join = |i: usize| -> bool { let mut k = i; while k > 0 { k -= 1; match jt(k) { J::T => continue, J::D | J::C => return true, _ => return false } } false };
    let next_join = |i: usize| -> Option<usize> { let mut k = i + 1; while k < cs.len() { match jt(k) { J::T => { k += 1; continue } J::D | J::R | J::C => return Some(k), _ => return None } } None };
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < cs.len() {
        let Some((t, f)) = info[i] else { out.push(cs[i]); i += 1; continue };
        if t == J::T || t == J::C || t == J::U { out.push(char::from_u32(f[0]).unwrap_or(cs[i])); i += 1; continue; }
        let jp = prev_join(i);
        // lam + alef ligature
        if cs[i] == '\u{0644}' && i + 1 < cs.len() {
            let lig = match cs[i + 1] { '\u{0622}' => Some(0xFEF5), '\u{0623}' => Some(0xFEF7), '\u{0625}' => Some(0xFEF9), '\u{0627}' => Some(0xFEFB), _ => None };
            if let Some(b) = lig { out.push(char::from_u32(if jp { b + 1 } else { b }).unwrap()); i += 2; continue; }
        }
        let jn = t == J::D && next_join(i).is_some();
        let idx = match (jp, jn) { (true, true) => 3, (true, false) => 1, (false, true) => 2, _ => 0 };
        let code = if f[idx] != 0 { f[idx] } else if jp { f[1] } else { f[0] };
        out.push(char::from_u32(code).unwrap_or(cs[i]));
        i += 1;
    }
    out
}

// ------------------------------------------------------------------ Arabic strings
fn ar_table() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| AR.iter().copied().collect())
}
const AR: &[(&str, &str)] = &[
    ("1 page, about {} of memory", "صفحة واحدة، تحتاج حوالي {} من الذاكرة"),
    ("All pages", "كل الصفحات"),
    ("Clear", "مسح"),
    ("Don't open", "لا تفتح"),
    ("Editing it needs about {} of memory, and Lamha may become slow.", "تعديلها يحتاج حوالي {} من الذاكرة، وقد يصبح لمحة بطيئاً."),
    ("Full size, best for small details.", "بالحجم الكامل، الأفضل للتفاصيل الصغيرة."),
    ("Lamha did not close normally last time. The details were saved in the problem log (Settings > About).", "لم يُغلق لمحة بشكل طبيعي في المرة السابقة. حُفظت التفاصيل في سجل المشاكل (الإعدادات > حول)."),
    ("Large picture", "صورة كبيرة"),
    ("No problems recorded.", "لا توجد مشاكل مسجلة."),
    ("One page", "صفحة واحدة"),
    ("Open PDF", "فتح ملف PDF"),
    ("Open a smaller copy", "فتح نسخة أصغر"),
    ("Open as it is", "فتحها كما هي"),
    ("Open the problem log", "فتح سجل المشاكل"),
    ("Page", "الصفحة"),
    ("Pages, for example 1-3, 5, 8", "الصفحات، مثلاً 1-3، 5، 8"),
    ("Problem log", "سجل المشاكل"),
    ("Saving makes a new PDF with only the opened pages (name_edited.pdf). The original file is not changed.", "الحفظ ينشئ ملف PDF جديداً فيه الصفحات المفتوحة فقط (الاسم_edited.pdf)، والملف الأصلي لا يتغير."),
    ("Show the folder", "عرض المجلد"),
    ("Some pages", "صفحات محددة"),
    ("That is more than Lamha can open at once ({} pages at most, and the memory this PC has free). Choose fewer pages, then open the rest later.", "هذا أكثر مما يستطيع لمحة فتحه مرة واحدة ({} صفحة كحد أقصى، وبحسب الذاكرة المتاحة في هذا الجهاز). اختر صفحات أقل، ثم افتح الباقي لاحقاً."),
    ("The copy is {} × {} pixels. The original file is not changed.", "النسخة بحجم {} × {} بكسل، والملف الأصلي لا يتغير."),
    ("This PC has about {} of memory free now, so it may not fit.", "المتاح الآن في هذا الجهاز حوالي {} من الذاكرة، فقد لا تكفي."),
    ("This many pages may make Lamha slow. Opening fewer pages at a time is smoother.", "هذا العدد من الصفحات قد يجعل لمحة بطيئاً. فتح صفحات أقل في كل مرة أسلس."),
    ("Use page numbers from 1 to {}, with commas and dashes.", "اكتب أرقام الصفحات من 1 إلى {}، مع الفواصل والشرطات."),
    ("When Lamha crashes or closes unexpectedly, it writes what happened and what was open into a table (errors.csv), so the problem can be found and fixed later.", "عندما يتعطل لمحة أو يُغلق فجأة، يكتب ما حدث وما كان مفتوحاً في جدول (errors.csv)، ليُعرف سبب المشكلة ويُصلح لاحقاً."),
    ("of {}", "من {}"),
    ("{} pages", "{} صفحة"),
    ("{} pages, about {} of memory", "{} صفحة، تحتاج حوالي {} من الذاكرة"),
    ("{} problems recorded.", "{} مشكلة مسجلة."),
    ("{} × {} pixels ({} million), file {}", "{} × {} بكسل ({} مليون)، حجم الملف {}"),
    ("About how big the file will be when saved, with the save settings", "الحجم التقريبي للملف عند حفظه، بإعدادات الحفظ الحالية"),
    ("All open files", "كل الملفات المفتوحة"),
    ("Black below (%)", "حد الأسود (٪)"),
    ("Changes the colours of the picture. Arrows, text and other items keep theirs.", "يغيّر ألوان الصورة. الأسهم والنصوص والعناصر الأخرى تبقى بألوانها."),
    ("Colours (black and white, grey...)", "الألوان (أبيض وأسود، رمادي...)"),
    ("Colours to remove: {} of 16 (click one to take it off)", "الألوان المختارة للحذف: {} من ١٦ (اضغط على لون لإزالته من القائمة)"),
    ("How many image pixels make one inch (2.54 cm). Screenshots are usually 96, printing usually 300.", "عدد البكسلات في البوصة (٢٫٥٤ سم). لقطات الشاشة عادة ٩٦، والطباعة عادة ٣٠٠."),
    ("Next file (Ctrl+Tab)", "الملف التالي (Ctrl+Tab)"),
    ("Previous file (Ctrl+Shift+Tab)", "الملف السابق (Ctrl+Shift+Tab)"),
    ("Resolution", "الدقة"),
    ("Strength (%)", "القوة (٪)"),
    ("The image shows the result. Nothing changes until you press Apply.", "الصورة تعرض النتيجة، ولا يتغير شيء حتى تضغط تطبيق."),
    ("Units", "الوحدة"),
    ("Grayscale", "رمادي"),
    ("Sepia", "بني قديم (سيبيا)"),
    ("Negative (invert)", "سالب (عكس الألوان)"),
    ("Warm", "دافئ"),
    ("Cool", "بارد"),
    ("More colourful", "ألوان أقوى"),
    ("Less colourful", "ألوان أهدأ"),
    ("Brighter", "أفتح"),
    ("Darker", "أغمق"),
    ("More contrast", "تباين أعلى"),
    ("Fewer colours (poster)", "ألوان أقل (ملصق)"),
    // capture
    ("Capture", "التقاط"), ("New capture", "لقطة جديدة"), ("Region", "منطقة"), ("Capture region", "التقاط منطقة"), ("Full screen", "الشاشة كاملة"), ("Window", "نافذة"),
    ("Scrolling", "مع التمرير"), ("Scrolling capture", "لقطة مع التمرير"), ("Repeat last region", "تكرار آخر منطقة"), ("Delay", "تأخير"),
    ("Region after {} s", "منطقة بعد {} ثوانٍ"), ("Full screen after {} s", "الشاشة كاملة بعد {} ثوانٍ"),
    // file
    ("Open", "فتح"), ("Open image", "فتح صورة"), ("Paste", "لصق"), ("Paste image", "لصق صورة"), ("Save", "حفظ"), ("Save as", "حفظ باسم"), ("Save all", "حفظ الكل"),
    ("Copy", "نسخ"), ("Undo", "تراجع"), ("Redo", "إعادة"), ("Image", "الصورة"), ("Settings", "الإعدادات"), ("Insert image", "إدراج صورة"),
    ("Resize", "تغيير الحجم"), ("Canvas size", "حجم المساحة"), ("Border", "إطار"), ("Watermark", "علامة مائية"), ("Caption", "تعليق"),
    ("Rotate left  (Ctrl+Shift+R)", "تدوير لليسار  (Ctrl+Shift+R)"), ("Rotate right  (Ctrl+R)", "تدوير لليمين  (Ctrl+R)"), ("Rotate left", "تدوير لليسار"), ("Rotate right", "تدوير لليمين"), ("Flip horizontal", "قلب أفقي"), ("Flip vertical", "قلب عمودي"),
    ("Remove colours", "مسح الألوان"), ("Merge", "دمج"), ("Merge images", "دمج الصور"), ("Close", "إغلاق"), ("Cancel", "إلغاء"), ("Apply", "تطبيق"), ("Apply (Enter)", "تطبيق (Enter)"),
    ("Light theme", "الوضع الفاتح"), ("Dark theme", "الوضع الداكن"), ("Switch light or dark", "تبديل الفاتح والداكن"),
    // tools
    ("Select & move", "تحديد وتحريك"), ("Pan the view", "تحريك العرض"), ("Arrow", "سهم"), ("Shapes", "أشكال"), ("Pen", "قلم"), ("Highlighter", "قلم تظليل"),
    ("Text", "نص"), ("Auto numbering", "ترقيم تلقائي"), ("Blur", "تمويه"), ("Pixelate", "تشويش"), ("Spotlight", "تسليط الضوء"), ("Crop", "قص"),
    ("Corner crop (scanner)", "قص بالزوايا (سكانر)"), ("Pick a colour", "أخذ لون من الصورة"),
    // panel
    ("Colour", "اللون"), ("Custom", "لون آخر"), ("Arrow style", "شكل السهم"), ("Shape", "الشكل"), ("Fill", "التعبئة"), ("None", "بدون"), ("Light", "خفيفة"), ("Solid", "كاملة"),
    ("Thickness", "السماكة"), ("Dashed line", "خط متقطع"), ("Font", "الخط"), ("Size", "الحجم"), ("Bold", "عريض"), ("Outline", "حدّ حول النص"), ("Background box", "خلفية النص"),
    ("White", "أبيض"), ("Yellow", "أصفر"), ("Black", "أسود"), ("Transparent", "شفاف"), ("Number shape", "شكل الرقم"), ("Style", "النمط"), ("Ring", "حلقة"),
    ("Numbering", "الترقيم"), ("This number", "هذا الرقم"), ("Next number", "الرقم التالي"), ("Renumber all", "إعادة الترقيم"), ("Restart at 1", "البدء من 1"),
    ("Strength", "القوة"), ("Darkness", "درجة التعتيم"), ("Oval", "بيضاوي"), ("You can add several bright areas.", "تقدر تضيف أكثر من منطقة مضيئة."),
    ("Opacity", "الشفافية"), ("Shadow", "ظل"), ("Rotation", "التدوير"), ("Reset", "إعادة ضبط"),
    ("Square", "مربع"), ("Auto detect", "كشف تلقائي"), ("Whole image", "الصورة كاملة"),
    ("Drag the 4 corners onto the edges of the paper, screen or board. The result is made straight.", "اسحب الزوايا الأربع إلى حواف الورقة أو الشاشة أو اللوح، وتصير الصورة مستقيمة."),
    ("Click anywhere on the image to take its colour. The colour code is also copied.", "اضغط على أي مكان في الصورة لأخذ لونه، ويُنسخ رمز اللون أيضاً."),
    ("Arrange", "الترتيب"), ("To front", "للأمام"), ("To back", "للخلف"), ("Duplicate", "تكرار"), ("Delete", "حذف"),
    ("Quick actions", "إجراءات سريعة"), ("Tips", "نصائح"), ("Selection", "العنصر المحدد"), ("Appearance", "المظهر"),
    ("Pick a tool. Right-click returns to Select. Ctrl + wheel zooms, Space + drag moves the view.", "اختر أداة. الزر الأيمن يرجعك للتحديد. Ctrl مع العجلة للتكبير، والمسافة مع السحب لتحريك العرض."),
    ("Double-click a text on the image to edit it.", "اضغط مرتين على النص في الصورة لتعديله."),
    // remove colours
    ("1. Click up to 16 colours on the image.\n2. Optional: drag a box to remove them only there.\n3. Press Apply.", "١. اضغط على حتى ١٦ لوناً في الصورة.\n٢. اختياري: اسحب مربعاً لمسحها داخله فقط.\n٣. اضغط تطبيق."),
    ("No colour picked yet", "لم تختر لوناً بعد"), ("Tolerance", "التسامح"), ("Soft edges", "نعومة الحواف"), ("Area: whole image", "المساحة: الصورة كاملة"), ("Area: {} x {} px", "المساحة: {} × {} بكسل"),
    ("Removed areas become transparent. JPG and PDF show them as white.", "الأجزاء الممسوحة تصير شفافة، وتظهر بيضاء في JPG وPDF."),
    // status & hints
    ("Ready", "جاهز"), ("Fit to window", "ملاءمة النافذة"),
    ("Click an item to move it, drag the dots to rotate or resize. Delete removes, Ctrl+D duplicates.", "اضغط على عنصر لتحريكه، واسحب النقاط للتدوير أو تغيير الحجم. Delete للحذف، وCtrl+D للتكرار."),
    ("Drag to move around. Ctrl + mouse wheel zooms.", "اسحب لتحريك العرض. Ctrl مع عجلة الماوس للتكبير."),
    ("Drag to draw. Shift keeps 45 degree angles.", "اسحب للرسم. Shift يثبّت الزوايا على 45 درجة."),
    ("Drag to draw. Shift keeps the same width and height.", "اسحب للرسم. Shift يساوي العرض والارتفاع."),
    ("Draw freely.", "ارسم بحرية."), ("Drag over text to highlight it. Hold Shift for a straight line.", "اسحب فوق النص لتظليله. Shift لخط مستقيم."),
    ("Click and type. Enter for a new line, Esc to finish.", "اضغط واكتب. Enter لسطر جديد، وEsc للإنهاء."),
    ("Click to place the next number. Drag to add a pointer.", "اضغط لوضع الرقم التالي، واسحب لإضافة مؤشر."),
    ("Drag over the area to hide.", "اسحب فوق المنطقة لإخفائها."), ("Drag over the area to keep bright.", "اسحب فوق المنطقة لإبقائها مضيئة."),
    ("Adjust the frame, then press Enter or Apply.", "عدّل الإطار ثم اضغط Enter أو تطبيق."), ("Drag the 4 corners, then press Enter or Apply.", "اسحب الزوايا الأربع ثم اضغط Enter أو تطبيق."),
    ("Click to take a colour from the image.", "اضغط لأخذ لون من الصورة."), ("Click colours to remove (up to 16). Drag to limit the area.", "اضغط على الألوان المراد مسحها (حتى ١٦). اسحب لتحديد المساحة."),
    // welcome
    ("Screen capture and image editor", "تصوير الشاشة وتعديل الصور"), ("You can also drag image files into this window.", "تقدر أيضاً تسحب ملفات الصور إلى هذه النافذة."),
    ("Lamha keeps running next to the clock; the shortcuts work from anywhere.", "لمحة يبقى يعمل بجانب الساعة، والاختصارات تعمل من أي مكان."),
    // messages
    ("Image copied to the clipboard", "نُسخت الصورة"), ("Copy failed: {}", "فشل النسخ: {}"), ("Clipboard is not available", "الحافظة غير متاحة"),
    ("There is no image in the clipboard", "لا توجد صورة في الحافظة"), ("Could not open {}: {}", "تعذر فتح {}: {}"), ("Could not save: {}", "تعذر الحفظ: {}"),
    ("Colour {} picked and copied", "تم أخذ اللون {} ونسخه"), ("Colours removed", "تم مسح الألوان"), ("No clear edges found, drag the corners by hand", "لم أجد حوافاً واضحة، اسحب الزوايا يدوياً"),
    ("Saved", "تم الحفظ"), ("Image saved", "تم حفظ الصورة"), ("{} images saved", "تم حفظ {} صور"), ("{} pages saved in one PDF", "تم حفظ {} صفحات في ملف PDF واحد"),
    ("Saved {} images, {} failed: {}", "تم حفظ {} صور، وفشلت {}: {}"),
    ("Open folder", "فتح المجلد"), ("Open the image", "فتح الصورة"), ("Open the file", "فتح الملف"), ("Don't ask again", "لا تسألني مرة أخرى"),
    ("What would you like to do now?", "ماذا تريد أن تفعل الآن؟"),
    // dialogs
    ("Width", "العرض"), ("Height", "الارتفاع"), ("Percent", "النسبة"), ("Keep proportions", "الحفاظ على النسبة"),
    ("Arrows, text and numbers stay editable.", "الأسهم والنصوص والأرقام تبقى قابلة للتعديل."),
    ("Add space around", "إضافة مساحة حولها"), ("Set exact size", "تحديد حجم دقيق"), ("All sides", "كل الجهات"), ("Different size for each side", "حجم مختلف لكل جهة"),
    ("Top", "أعلى"), ("Right", "يمين"), ("Bottom", "أسفل"), ("Left", "يسار"), ("Position of the image", "موضع الصورة"), ("Background", "الخلفية"),
    ("New size: {} x {} px", "الحجم الجديد: {} × {} بكسل"),
    ("Rounded corners", "زوايا دائرية"), ("Drop shadow", "ظل خارجي"),
    ("Watermark text", "نص العلامة المائية"), ("Logo image", "صورة شعار"), ("Choose image", "اختيار صورة"), ("Position", "الموضع"),
    ("Top left", "أعلى اليسار"), ("Top right", "أعلى اليمين"), ("Centre", "الوسط"), ("Bottom left", "أسفل اليسار"), ("Bottom right", "أسفل اليمين"),
    ("Repeat across the image", "تكرار على كامل الصورة"), ("Angle", "الزاوية"), ("Add", "إضافة"), ("Kind", "النوع"),
    ("The watermark can be moved and edited like any text. The repeated one is fixed into the image.", "تقدر تحرك العلامة وتعدّلها مثل أي نص. العلامة المكررة تُثبَّت في الصورة."),
    ("Caption text", "نص التعليق"), ("Below the image", "أسفل الصورة"), ("Above the image", "أعلى الصورة"), ("Alignment", "المحاذاة"), ("Text colour", "لون النص"),
    ("Images to join (in tab order):", "الصور المراد دمجها (بترتيب التبويبات):"), ("Open or paste at least two images first.", "افتح أو الصق صورتين على الأقل أولاً."),
    ("Side by side", "جنباً إلى جنب"), ("Stacked", "فوق بعض"), ("Grid", "شبكة"), ("Columns", "الأعمدة"), ("Gap", "المسافة"), ("Margin", "الهامش"), ("Same size", "نفس الحجم"),
    ("Save all images", "حفظ كل الصور"), ("{} open images", "{} صور مفتوحة"), ("Format", "الصيغة"), ("Put all images in one PDF (one page each)", "كل الصور في ملف PDF واحد (صفحة لكل صورة)"),
    ("Folder", "المجلد"), ("Browse", "استعراض"),
    ("Close image", "إغلاق الصورة"), ("This image has changes that are not saved.", "في هذه الصورة تعديلات غير محفوظة."), ("Close without saving", "إغلاق بدون حفظ"),
    ("Quit Lamha", "الخروج من لمحة"), ("Some images have changes that are not saved.", "بعض الصور فيها تعديلات غير محفوظة."), ("Save all and quit", "حفظ الكل والخروج"), ("Quit without saving", "الخروج بدون حفظ"),
    // settings
    ("General", "عام"), ("Shortcuts", "الاختصارات"), ("Saving", "الحفظ"), ("Language", "اللغة"), ("Theme", "المظهر"), ("Same as Windows", "مثل ويندوز"), ("Light mode", "فاتح"), ("Dark", "داكن"),
    ("Press the keys…", "اضغط المفاتيح…"), ("Change", "تغيير"), ("Turn off", "إيقاف"), ("Works", "يعمل"), ("Taken by another program", "مستخدم في برنامج آخر"), ("Off", "متوقف"),
    ("Print Screen key", "زر Print Screen"), ("Nothing", "لا شيء"),
    ("Click Change, then press the keys you want, for example Ctrl+Shift+1. Esc cancels.", "اضغط تغيير، ثم اضغط المفاتيح التي تريدها، مثل Ctrl+Shift+1. وEsc للإلغاء."),
    ("On Windows 11, turn off \"Use the Print screen key to open screen capture\" in Settings > Accessibility > Keyboard.", "في ويندوز 11 أوقف خيار \"استخدام زر Print screen لفتح التقاط الشاشة\" من الإعدادات > إمكانية الوصول > لوحة المفاتيح."),
    ("After a capture", "بعد اللقطة"), ("Open in editor", "فتح في المحرر"), ("Save to folder", "حفظ في المجلد"), ("Save and copy", "حفظ ونسخ"),
    ("Ask what to do after saving", "اسألني ماذا أفعل بعد الحفظ"), ("JPG quality", "جودة JPG"),
    ("Wheel steps per scroll", "خطوات العجلة في كل تمرير"), ("Wait after each scroll (ms)", "الانتظار بعد كل تمرير (ملّي ثانية)"), ("Maximum screens", "أقصى عدد شاشات"),
    ("Keep running next to the clock when the window is closed", "الاستمرار بجانب الساعة عند إغلاق النافذة"), ("Start with Windows", "التشغيل مع بداية ويندوز"),
    ("This shortcut is already used above.", "هذا الاختصار مستخدم في الأعلى."),
    // capture overlay & notices
    ("Edit", "تعديل"), ("Scroll", "تمرير"),
    ("These shortcuts are taken by another program: {}", "هذه الاختصارات مستخدمة في برنامج آخر: {}"),
    ("Screen capture works on Windows only", "التقاط الشاشة يعمل على ويندوز فقط"),
    ("Region after 3 seconds", "منطقة بعد ٣ ثوانٍ"), ("Open Lamha", "فتح لمحة"), ("Open save folder", "فتح مجلد الحفظ"), ("Exit", "خروج"),
    ("Click here to open the folder", "اضغط هنا لفتح المجلد"), ("Copy failed", "فشل النسخ"), ("Could not save", "تعذر الحفظ"),
    ("Click the window to capture   •   Esc to cancel", "اضغط على النافذة لتصويرها   •   Esc للإلغاء"),
    ("Select the part that scrolls (or click a window)   •   Esc to cancel", "حدد الجزء الذي يتحرك بالتمرير (أو اضغط على نافذة)   •   Esc للإلغاء"),
    ("Drag to select   •   Click a window   •   Enter = whole screen   •   Esc to cancel", "اسحب للتحديد   •   اضغط على نافذة   •   Enter للشاشة كاملة   •   Esc للإلغاء"),
    ("Scrolling: {} screens. Click here or press Esc to stop.", "جاري التمرير: {} شاشات. اضغط هنا أو Esc للإيقاف."),
    ("After selecting an area you can Edit, Save directly, Copy, or start a Scrolling capture. Click a window instead of dragging to capture just that window.", "بعد تحديد المنطقة تقدر تعدّلها، أو تحفظها مباشرة، أو تنسخها، أو تبدأ لقطة مع التمرير. واضغط على نافذة بدل السحب لتصوير النافذة فقط."),
    ("Text", "نص"), ("Logo image", "صورة شعار"),
    ("File", "ملف"), ("Recent files", "آخر الملفات المحفوظة"), ("Nothing saved yet", "لا توجد ملفات محفوظة بعد"), ("This file is no longer there", "هذا الملف لم يعد موجوداً"),
    ("Clear the list", "مسح القائمة"), ("Open image from clipboard", "فتح صورة من الحافظة"),
    ("Scroll the window yourself, slowly: {} screens. Esc or click here when done.", "مرّر النافذة بنفسك ببطء: {} شاشات. Esc أو اضغط هنا عند الانتهاء."),
    ("Too fast. Scroll back up a little, then go on slowly.", "سريع جداً. ارجع للأعلى قليلاً ثم أكمل ببطء."),
    ("Scroll automatically", "التمرير تلقائياً"), ("I scroll it myself", "أمرّر بنفسي"),
    ("After you pick the area, scroll the window slowly with the mouse. The app joins the pictures as you go. Press Esc when you reach the end.", "بعد تحديد المنطقة، مرّر النافذة ببطء بالماوس، والبرنامج يجمع الصور أثناء التمرير. اضغط Esc عند الوصول للنهاية."),
    ("If a window does not move by itself, the app switches to letting you scroll it.", "إذا لم تتحرك النافذة تلقائياً، ينتقل البرنامج إلى وضع التمرير بنفسك."),
    ("Rotate the image", "تدوير الصورة"), ("Canvas size by hand", "حجم المساحة يدوياً"), ("Rotate by any angle", "تدوير بأي زاوية"),
    ("Drag on the image to turn it, or type the angle. Shift keeps steps of 15 degrees. Enter applies.", "اسحب على الصورة لتدويرها أو اكتب الزاوية. Shift يدوّر بخطوات 15 درجة. Enter للتطبيق."),
    ("Drag the edges in to cut off extra parts, or out to add space. Enter applies.", "اسحب الحواف للداخل لقطع الزائد، أو للخارج لإضافة مساحة. Enter للتطبيق."),
    ("Drag on the image to turn it, or type the angle. The grid helps you line things up.", "اسحب على الصورة لتدويرها، أو اكتب الزاوية. الشبكة تساعدك على ضبط الاستقامة."),
    ("Angle", "الزاوية"), ("Cut off the empty corners", "قص الزوايا الفارغة"), ("Corners", "الزوايا"),
    ("Drag the blue edges in to cut off what you don't need, or out to add space. Drag inside the frame to move it.", "اسحب الحواف الزرقاء للداخل لقطع ما لا تحتاجه، أو للخارج لإضافة مساحة. اسحب من داخل الإطار لتحريكه."),
    ("New space", "المساحة الجديدة"), ("Cut off the plain edges", "قطع الحواف الفارغة تلقائياً"), ("No plain edges to cut off", "لا توجد حواف فارغة لقطعها"),
    ("Back to the image size", "الرجوع لحجم الصورة"), ("Exact numbers...", "أرقام دقيقة..."),
    ("Tool bar", "شريط الأدوات"), ("One column", "عمود واحد"), ("Two columns", "عمودان"), ("Bar at the top", "شريط في الأعلى"), ("Top and side", "أعلى وجانبي"),
    ("Icon size", "حجم الأيقونات"), ("Tick the tools to show. Tools that do not fit go under the three dots button. Right-click a tool to hide it.", "علّم الأدوات التي تريد ظهورها. الأدوات التي لا تتسع لها المساحة تظهر تحت زر النقاط الثلاث. اضغط بالزر الأيمن على أداة لإخفائها."),
    ("Top", "أعلى"), ("Side", "جانب"), ("Show all tools", "إظهار كل الأدوات"), ("Hide this tool", "إخفاء هذه الأداة"), ("Customise the tool bar...", "تخصيص شريط الأدوات..."),
    ("Hidden. Settings > Tool bar shows it again.", "تم الإخفاء. تقدر تظهرها من الإعدادات > شريط الأدوات."), ("More tools", "أدوات أخرى"), ("More", "المزيد"),
    ("Tool bar and mouse", "الأدوات والماوس"), ("About", "حول"),
    ("When it starts with Windows, Lamha waits next to the clock without opening its window. It opens at the size and place it had when you last closed it.", "عند التشغيل مع ويندوز ينتظر لمحة بجانب الساعة بدون فتح نافذته. وعند فتحها تظهر بنفس الحجم والمكان من آخر إغلاق."),
    ("Show the buttons (Edit, Save, Copy, Scrolling) after choosing the area", "إظهار الأزرار (تحرير، حفظ، نسخ، تمرير) بعد تحديد المنطقة"),
    ("Enter, a double click, a window or the full screen do this:", "عند Enter أو الضغط مرتين أو لقطة نافذة أو الشاشة كاملة:"), ("Straight after the capture:", "مباشرة بعد اللقطة:"),
    ("Copy to the clipboard", "نسخ إلى الحافظة"), ("With nothing ticked, the capture opens in the editor.", "إذا لم تختر شيئاً، تُفتح اللقطة في المحرر."),
    ("Right mouse button", "زر الماوس الأيمن"), ("One click on the picture", "ضغطة واحدة على الصورة"), ("Menu of all tools", "قائمة كل الأدوات"), ("Back to Select", "الرجوع لأداة التحديد"), ("Nothing", "لا شيء"),
    ("Double click switches to", "الضغط مرتين يختار"), ("A double click with the left button applies crop, rotate, canvas size and corner crop, like Enter.", "الضغط مرتين بالزر الأيسر يطبّق القص والتدوير وحجم المساحة وقص الزوايا، مثل Enter."),
    ("Select and view", "التحديد والعرض"), ("Draw and write", "الرسم والكتابة"), ("Hide and highlight", "الإخفاء والإبراز"), ("Crop, rotate and size", "القص والتدوير والحجم"), ("Colours", "الألوان"),
    ("Lamha is installed in Program Files, so Windows will ask for permission to replace it.", "لمحة مثبّت في Program Files، فسيطلب ويندوز إذنك لاستبداله."), ("Windows did not give permission to update", "لم يعطِ ويندوز إذن التحديث"),
    ("File names start with", "أسماء الملفات تبدأ بـ"),
    ("Lamha could not open its window.", "تعذّر على لمحة فتح نافذتها."), ("Lamha could not open because this PC's graphics card or its driver does not support the drawing method it needs (OpenGL 2.1 or newer). Updating the graphics card driver may help.", "تعذّر فتح لمحة لأن كرت الشاشة في هذا الجهاز أو تعريفه لا يدعم طريقة الرسم المطلوبة (OpenGL 2.1 أو أحدث). قد يفيد تحديث تعريف كرت الشاشة."), ("Details are saved in:", "التفاصيل محفوظة في:"),
    ("Outline around the letters", "خط خارجي حول الحروف"), ("Auto", "تلقائي"), ("Black or white, whichever stands out", "أسود أو أبيض، أيهما أوضح"), ("Outline thickness", "سُمك الخط الخارجي"),
    ("Fill strength (%)", "قوة التعبئة (%)"), ("Frame", "الإطار"), ("Box", "مربع"), ("Rounded box", "مربع بحواف دائرية"),
    ("Speech bubble", "فقاعة كلام"), ("Round speech bubble", "فقاعة كلام دائرية"), ("Thought cloud", "سحابة تفكير"), ("Hexagon", "سداسي"), ("Slanted box", "مربع مائل"), ("Frame colour", "لون الإطار"), ("Frame thickness", "سُمك الإطار"),
    ("How to use Lamha", "شرح استخدام لمحة"), ("Preparing the picture…", "جاري تجهيز الصورة…"), ("Layout", "ترتيب الصور"), ("Copies of each image", "نسخ من كل صورة"), ("Best fit", "أفضل توزيع"), ("Save as PDF: sharpness", "حفظ كـ PDF: الوضوح"),
    ("Small file", "ملف صغير"), ("Medium", "متوسط"), ("Sharp", "واضح"), ("Print quality", "جودة طباعة"), ("File size", "حجم الملفات"), ("Smaller PDF files (pictures stored as JPEG)", "ملفات PDF أصغر (الصور تُحفظ بصيغة JPEG)"), ("PDF picture quality", "جودة الصور في PDF"),
    ("Shrink large pictures when saving (longest side)", "تصغير الصور الكبيرة عند الحفظ (الضلع الأطول)"), ("Keep size", "بدون تصغير"), ("Pack PNG files tighter (same quality, a little slower)", "ضغط ملفات PNG أكثر (نفس الجودة، أبطأ قليلاً)"), ("Images and PDF", "الصور وملفات PDF"), ("Opened the first {} of {} pages", "فُتحت أول {} صفحة من {}"),
    ("Opened {} pages. Saving any page saves them all as one PDF.", "فُتحت {} صفحات. حفظ أي صفحة يحفظها كلها في ملف PDF واحد."), ("This PDF is locked with a password", "ملف PDF هذا محمي بكلمة مرور"),
    ("This file is not a PDF that Lamha can read", "لمحة لا يستطيع قراءة ملف PDF هذا"), ("This PDF has no pages", "ملف PDF هذا بلا صفحات"), ("Poster on several pages", "ملصق على عدة صفحات"), ("Pages across", "صفحات بالعرض"), ("Pages down", "صفحات بالطول"), ("Overlap for gluing (mm)", "جزء متكرر للصق (مم)"),
    ("File name and date at the top, page number at the bottom", "اسم الملف والتاريخ في الأعلى، ورقم الصفحة في الأسفل"), ("Sides of the paper", "وجها الورقة"), ("One side", "وجه واحد"), ("Both sides, long edge", "الوجهين، قلب من الطرف الطويل"),
    ("Both sides, short edge", "الوجهين، قلب من الطرف القصير"), ("Save as PDF", "حفظ كـ PDF"), ("The same pages, as a PDF file", "نفس الصفحات في ملف PDF"), ("Saved {} pages as PDF", "حُفظت {} صفحات في ملف PDF"), ("Tail side", "جهة ذيل الفقاعة"), ("Bottom left", "أسفل يسار"), ("Bottom right", "أسفل يمين"), ("Top left", "أعلى يسار"), ("Top right", "أعلى يمين"),
    ("Alignment and spacing", "المحاذاة والمسافات"), ("Centre", "وسط"), ("Letters (%)", "الحروف (%)"), ("Lines (%)", "الأسطر (%)"),
    ("Glow and shadow", "التوهج والظل"), ("Glow", "توهج"), ("Size (%)", "الحجم (%)"), ("Colour gradient", "تدرج لوني"), ("From the text colour to", "من لون النص إلى"), ("Search the guide", "ابحث في الشرح"), ("Nothing matches your search.", "لا توجد نتائج لبحثك."),
    ("Print", "طباعة"), ("Printer", "الطابعة"), ("No printer was found.", "لم يتم العثور على طابعة."), ("Printer settings", "إعدادات الطابعة"), ("Images", "الصور"), ("This image", "هذه الصورة"),
    ("All open images ({})", "كل الصور المفتوحة ({})"), ("Choose", "اختيار"), ("Paper", "الورق"), ("Portrait", "طولي"), ("Landscape", "عرضي"), ("Copies", "النسخ"), ("Margin (mm)", "الهامش (مم)"),
    ("Images on each page", "عدد الصور في كل صفحة"), ("Side by side", "جنباً إلى جنب"), ("One under another", "واحدة تحت الأخرى"), ("Space between (mm)", "المسافة بينها (مم)"), ("Image size", "حجم الصورة"),
    ("Fit", "ملاءمة"), ("Fill (cut edges)", "ملء (قص الأطراف)"), ("Half page", "نصف صفحة"), ("Quarter page", "ربع صفحة"), ("Actual size", "الحجم الحقيقي"), ("Width (cm)", "العرض (سم)"), ("Height (cm)", "الارتفاع (سم)"),
    ("More", "المزيد"), ("File name under each image", "اسم الملف تحت كل صورة"), ("Cutting lines around each image", "خطوط قص حول كل صورة"), ("Black and white", "أبيض وأسود"), ("Page {} of {}", "صفحة {} من {}"),
    ("Sheets to print: {}", "عدد الأوراق: {}"), ("Sent {} pages to the printer", "أُرسلت {} صفحات للطابعة"), ("Printing did not work:", "لم تنجح الطباعة:"), ("This printer could not be opened", "تعذّر فتح هذه الطابعة"),
    ("The printer did not accept the job", "الطابعة لم تقبل الطباعة"), ("Printing stopped", "توقفت الطباعة"),
    ("Updates", "التحديثات"), ("Check for a new version when Lamha starts", "التحقق من وجود نسخة جديدة عند تشغيل لمحة"), ("Check now", "تحقق الآن"), ("Checking…", "جاري التحقق…"),
    ("You have the latest version ({})", "عندك أحدث نسخة ({})"), ("Version {} is available", "النسخة {} متوفرة"), ("Could not check:", "تعذّر التحقق:"), ("This is version {}", "هذه النسخة {}"),
    ("Update Lamha", "تحديث لمحة"), ("You have version {}.", "عندك النسخة {}."), ("Lamha downloads the new version from GitHub, replaces itself and starts again. Your settings stay as they are.", "يحمّل لمحة النسخة الجديدة من GitHub، ويستبدل نفسه ويعيد التشغيل. إعداداتك تبقى كما هي."),
    ("Save or close your open images first.", "احفظ الصور المفتوحة أو أغلقها أولاً."), ("Update now", "حدّث الآن"), ("Later", "لاحقاً"), ("Skip this version", "تخطَّ هذه النسخة"), ("See it on GitHub", "عرضها على GitHub"),
    ("Downloading the new version…", "جاري تحميل النسخة الجديدة…"), ("Starting the new version…", "جاري تشغيل النسخة الجديدة…"), ("The update did not work.", "لم ينجح التحديث."), ("Try again", "حاول مرة أخرى"),
    ("Download it from GitHub", "تحميلها من GitHub"), ("Lamha was updated to version {}", "تم تحديث لمحة إلى النسخة {}"), ("Lamha {} is available. Click here to update.", "لمحة {} متوفرة. اضغط هنا للتحديث."),
    ("No release with a program file was found on GitHub", "لم يوجد إصدار فيه ملف البرنامج على GitHub"), ("The download was incomplete", "التحميل لم يكتمل"), ("The downloaded file is not a Windows program", "الملف المحمّل ليس برنامج ويندوز"),
    ("The downloaded file does not match the release", "الملف المحمّل لا يطابق الإصدار"), ("Could not write the new version", "تعذّر حفظ النسخة الجديدة"), ("No internet connection", "لا يوجد اتصال بالإنترنت"),
    ("Could not reach GitHub", "تعذّر الوصول إلى GitHub"), ("The download stopped", "توقف التحميل"), ("This folder cannot be changed, so download the new version from GitHub", "لا يمكن تعديل مجلد البرنامج، فحمّل النسخة الجديدة من GitHub"),
    ("Lamha", "لمحة"), ("Lamha - screen capture", "لمحة - تصوير الشاشة"), ("About Lamha", "عن لمحة"), ("Developer", "المطور"), ("Email", "البريد"), ("Phone", "الهاتف"),
    ("Screen capture and image editor for Windows", "تصوير الشاشة وتعديل الصور لويندوز"), ("Copy email", "نسخ البريد"), ("Copy number", "نسخ الرقم"), ("Copied", "تم النسخ"),
    ("Select an area", "تحديد جزء"), ("Selection", "الجزء المحدد"),
    ("Drag to select part of the image. Drag from inside it to move it, with Ctrl to move a copy. Enter crops, Ctrl+C copies, Delete clears.", "اسحب لتحديد جزء من الصورة. اسحب من داخله لتحريكه، ومع Ctrl تتحرك نسخة منه. Enter للقص، Ctrl+C للنسخ، Delete للمسح."),
    ("Drag on the image to select the part you want. Ctrl+A selects the whole image.", "اسحب على الصورة لتحديد الجزء الذي تريده. Ctrl+A يحدد الصورة كلها."),
    ("Crop to the selection (Enter)", "قص الصورة على التحديد (Enter)"), ("Copy the selection (Ctrl+C)", "نسخ الجزء المحدد (Ctrl+C)"),
    ("Cut the selection (Ctrl+X)", "قطع الجزء المحدد (Ctrl+X)"), ("Make a movable copy", "عمل نسخة منه قابلة للتحريك"), ("Clear the selection (Delete)", "مسح الجزء المحدد (Delete)"),
    ("Leave the empty spot see-through", "اترك مكانه الفارغ شفافاً"),
    ("To move it, drag from inside the selection. Hold Ctrl while you start dragging to move a copy and keep the original.", "لتحريكه، اسحب من داخل التحديد. اضغط Ctrl مع بداية السحب لتحريك نسخة منه وإبقاء الأصل في مكانه."),
    ("The empty spot is filled with the colour around it.", "يُملأ المكان الفارغ بلون ما حوله."),
    ("The selected part was copied", "تم نسخ الجزء المحدد"),
    ("Picture on top", "الصورة المضافة"), ("Crop this picture", "قص هذه الصورة"), ("Stretch corners", "شد الزوايا بحرية"), ("Back to rectangle", "إرجاعها مستطيلة"),
    ("Drag each blue corner onto the part of the background it should cover. The picture turns see-through while you drag.", "اسحب كل زاوية زرقاء إلى المكان المطلوب في الصورة الخلفية. تصير الصورة شبه شفافة أثناء السحب حتى ترى ما خلفها."),
    ("Crop the picture first if needed, then stretch its corners to fit.", "قص الصورة أولاً إذا احتجت، ثم شد زواياها لتطابق المكان."),
    ("Save every capture automatically to the folder", "حفظ كل لقطة تلقائياً في المجلد"),
    ("When this is on, each screenshot is saved as soon as it is taken, whatever happens next. Edits you save later go into the same file.", "عند تفعيله تُحفظ كل لقطة فور التقاطها، مهما اخترت بعدها. والتعديلات التي تحفظها لاحقاً تُحفظ في نفس الملف."),
];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn joins_and_orders() {
        set_lang("ar");
        // "سلام" -> seen initial, lam-alef final ligature, meem final, in reversed visual order
        let v = vis("سلام");
        let cs: Vec<u32> = v.chars().map(|c| c as u32).collect();
        assert_eq!(cs, vec![0xFEE1, 0xFEFC, 0xFEB3]);
        // numbers keep their order inside Arabic
        let v = vis("حفظ 12 صورة");
        assert!(v.contains("12"));
        set_lang("en");
        assert_eq!(tr("Save"), "Save");
    }
}
