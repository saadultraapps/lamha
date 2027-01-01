//! The guide to every feature, opened with F1 or the "?" button.
//! Each topic has an English and an Arabic title, and each line an English and an Arabic text.

pub struct Topic { pub en: &'static str, pub ar: &'static str, pub lines: &'static [(&'static str, &'static str)] }

pub const TOPICS: &[Topic] = &[
    Topic { en: "Getting started", ar: "البداية", lines: &[
        ("Lamha starts next to the clock. Click its icon there for the capture menu, open an image from the clipboard, or open settings.", "يبدأ لمحة بجوار الساعة. اضغط أيقونته هناك لتظهر قائمة التصوير، أو لفتح صورة من الحافظة، أو لفتح الإعدادات."),
        ("Take a screenshot with a shortcut key or from the tray menu. The picture opens in the editor, where you can draw on it, fix it and save it.", "خذ لقطة شاشة بمفتاح اختصار أو من قائمة الأيقونة. تُفتح الصورة في المحرر، وفيه ترسم عليها وتعدّلها وتحفظها."),
        ("Every open image has its own tab at the top. Each tab keeps its own undo history.", "لكل صورة مفتوحة تبويب خاص بها في الأعلى، ولكل تبويب سجل تراجع مستقل."),
        ("The window opens at the size it had when you last closed it.", "تفتح النافذة بالحجم الذي كانت عليه عند آخر إغلاق."),
    ]},
    Topic { en: "Taking screenshots", ar: "التقاط الشاشة", lines: &[
        ("Region (Ctrl+Shift+1): drag a box around the part you want. Print Screen does the same when it is turned on in settings.", "منطقة (Ctrl+Shift+1): اسحب مربعاً حول الجزء الذي تريده. زر Print Screen يفعل نفس الشيء إذا كان مفعّلاً في الإعدادات."),
        ("Full screen (Ctrl+Shift+2): the whole screen at once.", "ملء الشاشة (Ctrl+Shift+2): الشاشة كاملة مرة واحدة."),
        ("Window (Ctrl+Shift+3): click a window to capture just that window.", "نافذة (Ctrl+Shift+3): اضغط على نافذة لتصويرها وحدها."),
        ("Scrolling (Ctrl+Shift+4): pick a page in a browser or program, and Lamha scrolls it and joins the parts into one long picture.", "تمرير (Ctrl+Shift+4): اختر صفحة في متصفح أو برنامج، ولمحة يمررها ويجمع الأجزاء في صورة طويلة واحدة."),
        ("Repeat the last capture (Ctrl+Shift+5), and open the clipboard image (Ctrl+Shift+6).", "إعادة آخر التقاط (Ctrl+Shift+5)، وفتح صورة الحافظة (Ctrl+Shift+6)."),
        ("Timer: wait a few seconds before the capture, to open a menu first.", "المؤقت: ينتظر بضع ثوانٍ قبل التصوير، لتفتح قائمة مثلاً."),
        ("Inside the editor, Ctrl+N starts a new region capture.", "داخل المحرر، Ctrl+N يبدأ التقاط منطقة جديدة."),
        ("Every shortcut can be changed in Settings, Shortcuts.", "يمكن تغيير كل الاختصارات من الإعدادات، تبويب الاختصارات."),
    ]},
    Topic { en: "After a capture", ar: "بعد الالتقاط", lines: &[
        ("In Settings, Capture, choose what happens: show the options buttons, save straight away, open in the editor, copy to the clipboard, or all three together.", "من الإعدادات، تبويب الالتقاط، اختر ما يحدث: إظهار أزرار الخيارات، أو الحفظ مباشرة، أو الفتح في المحرر، أو النسخ للحافظة، أو الثلاثة معاً."),
        ("Auto save keeps every screenshot in your save folder without asking.", "الحفظ التلقائي يحفظ كل لقطة في مجلد الحفظ بدون سؤال."),
        ("The save folder is Pictures\\Lamha_shots and files start with SSLamha. Both can be changed in Settings, Saving.", "مجلد الحفظ هو Pictures\\Lamha_shots وأسماء الملفات تبدأ بـ SSLamha، ويمكن تغييرهما من الإعدادات، تبويب الحفظ."),
    ]},
    Topic { en: "Drawing and marking", ar: "الرسم والتعليم", lines: &[
        ("Select & move (V): click anything you added to move it, resize it from its handles, or turn it from the round handle.", "تحديد وتحريك (V): اضغط أي عنصر أضفته لتحركه، أو تغيّر حجمه من مقابضه، أو تديره من المقبض الدائري."),
        ("Arrow (A): many arrow styles, straight or curved. Drag the middle point to bend it.", "السهم (A): أشكال كثيرة للأسهم، مستقيمة أو منحنية. اسحب النقطة الوسطى لتثنيه."),
        ("Shapes (R): rectangle, rounded box, circle, star, speech bubbles, cloud, hexagon and more, empty or filled.", "الأشكال (R): مستطيل، مربع بزوايا مستديرة، دائرة، نجمة، فقاعات كلام، سحابة، سداسي وغيرها، فارغة أو معبأة."),
        ("Pen (P) and Highlighter (M): draw freely. The highlighter is see-through, like a marker pen.", "القلم (P) والهايلايتر (M): رسم حر. الهايلايتر شفاف مثل قلم التظليل."),
        ("Auto numbering (N): each click adds the next number, in a shape and style you choose. Numbers, letters or Roman numerals.", "الترقيم التلقائي (N): كل ضغطة تضيف الرقم التالي، بالشكل والنمط الذي تختاره. أرقام أو حروف أو أرقام رومانية."),
        ("Blur (B) and Pixelate (X): hide private details such as names and numbers.", "التمويه (B) والبكسلة (X): لإخفاء التفاصيل الخاصة مثل الأسماء والأرقام."),
        ("Spotlight (S): darken everything except the part you want people to look at.", "التسليط (S): يعتم كل شيء ما عدا الجزء الذي تريد لفت النظر إليه."),
        ("Pick a colour (I): take a colour from the picture for your next drawing.", "التقاط لون (I): خذ لوناً من الصورة لتستخدمه في الرسم."),
        ("The side panel changes each tool: colour, thickness, dashed line, shadow and see-through level.", "اللوحة الجانبية تغيّر إعدادات كل أداة: اللون، السُّمك، الخط المتقطع، الظل ودرجة الشفافية."),
        ("Ctrl+D duplicates the selected item, Delete removes it, and the arrow keys nudge it (with Shift, 10 pixels at a time).", "Ctrl+D ينسخ العنصر المحدد، Delete يحذفه، وأسهم لوحة المفاتيح تحركه قليلاً (ومع Shift عشر بكسلات)."),
    ]},
    Topic { en: "Text", ar: "النص", lines: &[
        ("Text (T): click on the picture and type. Arabic and English are both written correctly.", "النص (T): اضغط على الصورة واكتب. العربي والإنجليزي يُكتبان بشكل صحيح."),
        ("Choose the font, size and bold from the side panel.", "اختر الخط والحجم والخط العريض من اللوحة الجانبية."),
        ("Outline: a line around each letter. Leave it on Auto for a colour that stands out, or pick your own colour and thickness.", "الخط الخارجي: خط حول كل حرف. اتركه على تلقائي ليختار لوناً واضحاً، أو اختر لونه وسُمكه بنفسك."),
        ("Fill: a colour behind the text. The Fill strength slider makes it see-through.", "التعبئة: لون خلف النص، وشريط قوة التعبئة يجعلها شفافة."),
        ("Frame: put the text in a box, oval, speech bubble, cloud and other shapes, with its own colour and thickness.", "الإطار: ضع النص داخل مربع أو بيضاوي أو فقاعة كلام أو سحابة وأشكال أخرى، بلون وسُمك خاصين."),
        ("Double-click a text to change its words.", "اضغط مرتين على النص لتعديل كلماته."),
    ]},
    Topic { en: "Crop, rotate and canvas", ar: "القص والتدوير والكانفاس", lines: &[
        ("Crop (C): drag the edges, then press Enter or double-click the picture.", "القص (C): اسحب الأطراف، ثم اضغط Enter أو اضغط مرتين على الصورة."),
        ("Corner crop (K): move the four corners onto a paper or screen in the photo, and Lamha straightens it like a scanner.", "القص بالزوايا (K): ضع الزوايا الأربع على ورقة أو شاشة في الصورة، ولمحة يعدّلها ويجعلها مستقيمة مثل الماسح الضوئي."),
        ("Rotate the image (O): type an angle or turn it by hand. Ctrl+R turns it right and Ctrl+Shift+R turns it left.", "تدوير الصورة (O): اكتب الزاوية أو أدرها بيدك. Ctrl+R يدير لليمين وCtrl+Shift+R لليسار."),
        ("Canvas size by hand (G): drag the edges out to add space, or in to cut off extra parts.", "حجم الكانفاس يدوياً (G): اسحب الأطراف للخارج لإضافة مساحة، أو للداخل لقص الأجزاء الزائدة."),
        ("Any step that waits for Enter also works with a double-click on the picture.", "أي خطوة تنتظر Enter تعمل أيضاً بالضغط مرتين على الصورة."),
    ]},
    Topic { en: "Selecting part of the picture", ar: "تحديد جزء من الصورة", lines: &[
        ("Select an area (L): drag a box over part of the picture.", "تحديد منطقة (L): اسحب مربعاً فوق جزء من الصورة."),
        ("Then cut it (Ctrl+X), copy it (Ctrl+C), drag it to a new place, delete it (Delete), or crop to it (Enter).", "بعدها تقدر تقصه (Ctrl+X)، أو تنسخه (Ctrl+C)، أو تسحبه لمكان جديد، أو تمسحه (Delete)، أو تقص الصورة عليه (Enter)."),
        ("Ctrl+A selects the whole picture.", "Ctrl+A يحدد الصورة كاملة."),
    ]},
    Topic { en: "Image over image", ar: "صورة فوق صورة", lines: &[
        ("Paste (Ctrl+V) or Insert image puts a picture on top of the current one.", "اللصق (Ctrl+V) أو إدراج صورة يضع صورة فوق الصورة الحالية."),
        ("Drag its corners to stretch it into any shape, to fit a part of the picture behind it. It turns half see-through while you drag, so you can line it up.", "اسحب زواياها لتمطها بأي شكل لتناسب جزءاً من الصورة الخلفية. تصبح نصف شفافة أثناء السحب لتضبط مكانها."),
        ("Crop it from its own handles, and turn it from the round handle.", "قصها من مقابضها، وأدرها من المقبض الدائري."),
        ("Merge: put several open images side by side or one under another in one picture.", "الدمج: ضع عدة صور مفتوحة جنباً إلى جنب أو فوق بعضها في صورة واحدة."),
    ]},
    Topic { en: "Remove colours (background)", ar: "حذف الألوان (الخلفية)", lines: &[
        ("Remove colours (E): pick up to three colours and the area to clean. Those colours turn see-through there, without any AI.", "حذف الألوان (E): اختر حتى ثلاثة ألوان والمنطقة المطلوبة، فتصبح هذه الألوان شفافة فيها، بدون ذكاء اصطناعي."),
        ("The tolerance slider decides how close a colour must be to be removed. Press Enter to apply.", "شريط التفاوت يحدد مدى قرب اللون ليُحذف. اضغط Enter للتطبيق."),
        ("Save as PNG or WebP to keep the see-through parts.", "احفظ بصيغة PNG أو WebP لتبقى الأجزاء الشفافة."),
    ]},
    Topic { en: "The Image menu", ar: "قائمة الصورة", lines: &[
        ("Resize (F2): change the picture size in pixels or percent.", "تغيير الحجم (F2): غيّر حجم الصورة بالبكسل أو بالنسبة المئوية."),
        ("Canvas size: add space around the picture in any colour.", "حجم الكانفاس: أضف مساحة حول الصورة بأي لون."),
        ("Border, Watermark and Caption: add a frame, your name or logo text, or a line of text under the picture.", "الإطار والعلامة المائية والتعليق: أضف إطاراً، أو اسمك أو نص شعارك، أو سطراً تحت الصورة."),
        ("Flip horizontal or vertical, and rotate by any angle.", "القلب أفقياً أو رأسياً، والتدوير بأي زاوية."),
    ]},
    Topic { en: "Saving and files", ar: "الحفظ والملفات", lines: &[
        ("Save (Ctrl+S), Save as (Ctrl+Shift+S): PNG, JPG, PDF, BMP or WebP.", "حفظ (Ctrl+S)، حفظ باسم (Ctrl+Shift+S): PNG أو JPG أو PDF أو BMP أو WebP."),
        ("Save all (Ctrl+Alt+S): every open image in one format, or all of them as pages of one PDF.", "حفظ الكل (Ctrl+Alt+S): كل الصور المفتوحة بصيغة واحدة، أو كلها كصفحات في ملف PDF واحد."),
        ("After saving, Lamha offers to open the folder or the file, with one question for a group.", "بعد الحفظ يعرض لمحة فتح المجلد أو الملف، بسؤال واحد للمجموعة."),
        ("File, Recent files lists the last ten files you saved.", "ملف، الملفات الأخيرة تعرض آخر عشرة ملفات حفظتها."),
        ("Copy (Ctrl+C) puts the finished picture on the clipboard, to paste anywhere.", "نسخ (Ctrl+C) يضع الصورة النهائية في الحافظة لتلصقها في أي مكان."),
    ]},
    Topic { en: "Printing", ar: "الطباعة", lines: &[
        ("Print (Ctrl+P) opens the print window with a preview of every page.", "طباعة (Ctrl+P) تفتح نافذة الطباعة مع معاينة لكل صفحة."),
        ("Print this image, all open images, or only the ones you tick.", "اطبع هذه الصورة، أو كل الصور المفتوحة، أو الصور التي تحددها فقط."),
        ("Image size: fit the page, fill it (the edges are cut), half page, quarter page, actual size, or your own size in centimetres.", "حجم الصورة: ملاءمة الصفحة، أو ملؤها (تُقص الأطراف)، أو نصف صفحة، أو ربع صفحة، أو الحجم الحقيقي، أو حجم تحدده بالسنتيمتر."),
        ("Put 2 to 9 images on each page, side by side or one under another.", "ضع من 2 إلى 9 صور في كل صفحة، جنباً إلى جنب أو واحدة تحت الأخرى."),
        ("Choose the paper (A4, A3, A5, Letter, Legal), portrait or landscape, copies and margin.", "اختر الورق (A4 أو A3 أو A5 أو Letter أو Legal)، طولي أو عرضي، عدد النسخ والهامش."),
        ("Extras: the file name under each image, cutting lines, and black and white. Printer settings opens your printer's own options.", "إضافات: اسم الملف تحت كل صورة، خطوط القص، والأبيض والأسود. زر إعدادات الطابعة يفتح خيارات الطابعة نفسها."),
    ]},
    Topic { en: "Keyboard shortcuts", ar: "اختصارات لوحة المفاتيح", lines: &[
        ("Esc, one step at a time: leave the current tool or selection, then close this image and show the next one, and with no image left hide Lamha next to the clock.", "Esc خطوة بخطوة: يخرج من الأداة أو التحديد الحالي، ثم يغلق الصورة الحالية ويعرض التالية، وإذا لم تبق صور يخفي لمحة بجوار الساعة."),
        ("Ctrl+Tab or Ctrl+Page Down: next image. Ctrl+Shift+Tab or Ctrl+Page Up: previous image. Ctrl+W: close this image.", "Ctrl+Tab أو Ctrl+Page Down: الصورة التالية. Ctrl+Shift+Tab أو Ctrl+Page Up: الصورة السابقة. Ctrl+W: إغلاق الصورة الحالية."),
        ("Ctrl+Z undo, Ctrl+Y redo, Ctrl+O open, Ctrl+V paste, Ctrl+P print, Ctrl+N new capture.", "Ctrl+Z تراجع، Ctrl+Y إعادة، Ctrl+O فتح، Ctrl+V لصق، Ctrl+P طباعة، Ctrl+N التقاط جديد."),
        ("Ctrl+plus and Ctrl+minus zoom, Ctrl+0 or Home fits the picture to the window, Ctrl+1 shows it at actual size.", "Ctrl+زائد وCtrl+ناقص للتكبير والتصغير، Ctrl+0 أو Home لملاءمة الصورة للنافذة، Ctrl+1 للحجم الحقيقي."),
        ("Each tool has its own letter, shown when you point at its button: V, L, H, A, R, P, M, T, N, B, X, S, C, K, O, G, I, E.", "لكل أداة حرف خاص يظهر عند الوقوف على زرها: V وL وH وA وR وP وM وT وN وB وX وS وC وK وO وG وI وE."),
        ("F1 opens this guide. F2 opens Resize.", "F1 يفتح هذا الشرح. F2 يفتح تغيير الحجم."),
    ]},
    Topic { en: "Tool bar and mouse", ar: "شريط الأدوات والماوس", lines: &[
        ("In Settings, Tool bar and mouse, choose the icon size, which tools show, and the layout: one bar, two rows, or a top bar with a side bar.", "من الإعدادات، تبويب شريط الأدوات والماوس، اختر حجم الأيقونات، والأدوات الظاهرة، وشكل الشريط: شريط واحد، أو صفين، أو شريط علوي مع شريط جانبي."),
        ("When the window is narrow, the hidden buttons wait under the three dots button.", "عندما تكون النافذة ضيقة، تجد الأزرار المخفية تحت زر النقاط الثلاث."),
        ("The right mouse button can pick a tool, a tool for double-click, or a menu of all the tools grouped by kind.", "زر الماوس الأيمن يمكن أن يختار أداة، وأداة للضغط المزدوج، أو قائمة بكل الأدوات مقسمة حسب النوع."),
        ("Drag with the middle button or hold Space to move around a big picture, and use the wheel with Ctrl to zoom.", "اسحب بزر الماوس الأوسط أو اضغط المسافة مع السحب للتنقل في الصورة الكبيرة، واستخدم العجلة مع Ctrl للتكبير."),
    ]},
    Topic { en: "Settings and updates", ar: "الإعدادات والتحديثات", lines: &[
        ("Settings are in tabs: General, Capture, Shortcuts, Saving, Tool bar and mouse, and About.", "الإعدادات مقسمة لتبويبات: عام، الالتقاط، الاختصارات، الحفظ، شريط الأدوات والماوس، وحول البرنامج."),
        ("Choose English or Arabic for the interface, and a light or dark look (the sun and moon button).", "اختر الإنجليزية أو العربية للواجهة، والشكل الفاتح أو الداكن (زر الشمس والقمر)."),
        ("Lamha checks GitHub for a new version and can update itself without downloading the setup again.", "يتحقق لمحة من GitHub عن نسخة جديدة ويمكنه تحديث نفسه بدون تحميل ملف التثبيت من جديد."),
        ("The Windows 7 edition gets only Windows 7 updates.", "نسخة ويندوز 7 تتلقى تحديثات ويندوز 7 فقط."),
        ("If something goes wrong, the log file is in %LOCALAPPDATA%\\Lamha\\lamha.log.", "إذا حدثت مشكلة، ملف السجل موجود في %LOCALAPPDATA%\\Lamha\\lamha.log."),
    ]},
];
