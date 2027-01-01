//! `lakta --selftest <dir>` renders every tool into images so they can be checked without a screen.
use crate::doc::Document;
use crate::obj::*;
use eframe::egui::{pos2, Rect, Vec2};
use std::path::Path;

pub fn run(dir: &Path, input: Option<&Path>) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let base = match input { Some(p) => image::open(p).map_err(|e| e.to_string())?.to_rgba8(), None => image::RgbaImage::from_pixel(1600, 1000, image::Rgba([245, 246, 250, 255])) };
    let mut d = Document::new(base, "selftest");
    let font = crate::text::default_font();
    let mut id = 0u64;
    let mut mk = |kind: Kind, color: Rgba, width: f32| { id += 1; Obj { id, kind, color, width, dashed: false, shadow: true, opacity: 1.0, rot: 0.0 } };
    let colors = [Rgba([255, 59, 48, 255]), Rgba([52, 199, 89, 255]), Rgba([0, 122, 255, 255]), Rgba([175, 82, 222, 255]), Rgba([255, 149, 0, 255])];
    // arrows
    for (i, (_, st)) in ARROW_PRESETS.iter().enumerate() {
        let x = 30.0 + (i % 5) as f32 * 150.0; let y = 30.0 + (i / 5) as f32 * 90.0;
        let a = pos2(x, y + 60.0); let b = pos2(x + 120.0, y + 10.0);
        let ctrl = if st.body == Body::Curved { pos2(x + 20.0, y - 10.0) } else { curve_mid(a, a.lerp(b, 0.5), b) };
        let mut o = mk(Kind::Arrow { a, b, ctrl, style: *st }, colors[i % 5], 6.0);
        if i == 13 { o.dashed = true; }
        d.objs.push(o);
    }
    // shapes
    for (i, (_, sk)) in SHAPES.iter().enumerate() {
        let x = 30.0 + (i % 10) as f32 * 105.0; let y = 320.0 + (i / 10) as f32 * 105.0;
        let fill = if i % 3 == 0 { Some(colors[i % 5].with_alpha(0.3)) } else { None };
        d.objs.push(mk(Kind::Shape { rect: Rect::from_min_size(pos2(x, y), Vec2::splat(85.0)), shape: *sk, fill }, colors[(i + 1) % 5], 4.0));
    }
    // stamps
    for (i, (_, ss)) in STAMP_SHAPES.iter().enumerate() {
        let style = [StampStyle::Solid, StampStyle::Ring, StampStyle::Outline][i % 3];
        let fmt = NUM_FORMATS[i % NUM_FORMATS.len()].1;
        d.objs.push(mk(Kind::Stamp { c: pos2(1110.0 + (i % 4) as f32 * 120.0, 60.0 + (i / 4) as f32 * 110.0), num: i as u32 + 1, fmt, shape: *ss, style, size: 64.0 }, colors[i % 5], 4.0));
    }
    // text: Arabic, English, mixed
    let ts = |size: f32, bg: Option<Rgba>, outline: bool| TextStyle::plain(size, font.clone(), true, bg, outline);
    d.objs.push(mk(Kind::Text { pos: pos2(1560.0, 420.0), text: "مرحبا بك في لمحة".into(), style: ts(48.0, None, false) }, Rgba([20, 20, 20, 255]), 1.0));
    d.objs.push(mk(Kind::Text { pos: pos2(1560.0, 490.0), text: "السعر 250 ريال - عرض 2026".into(), style: ts(36.0, Some(Rgba([255, 204, 0, 255])), false) }, Rgba([20, 20, 20, 255]), 1.0));
    d.objs.push(mk(Kind::Text { pos: pos2(1560.0, 560.0), text: "سطر أول\nوالسطر الثاني أطول قليلاً".into(), style: ts(34.0, None, true) }, Rgba([255, 59, 48, 255]), 1.0));
    d.objs.push(mk(Kind::Text { pos: pos2(1150.0, 690.0), text: "Hello Lamha 123".into(), style: ts(36.0, None, false) }, Rgba([0, 122, 255, 255]), 1.0));
    // pen + highlighter
    let pts: Vec<_> = (0..60).map(|i| pos2(40.0 + i as f32 * 8.0, 700.0 + (i as f32 * 0.4).sin() * 30.0)).collect();
    d.objs.push(mk(Kind::Pen { pts: pts.clone(), highlighter: false }, colors[2], 5.0));
    let hl: Vec<_> = (0..40).map(|i| pos2(40.0 + i as f32 * 12.0, 780.0)).collect();
    d.objs.push(mk(Kind::Pen { pts: hl, highlighter: true }, Rgba([255, 235, 59, 255]), 26.0));
    d.objs.push(mk(Kind::Text { pos: pos2(50.0, 760.0), text: "highlighted text under the marker".into(), style: ts(28.0, None, false) }, Rgba([30, 30, 30, 255]), 1.0));
    // blur / pixelate over the arabic text
    d.objs.push(mk(Kind::Blur { rect: Rect::from_min_max(pos2(1150.0, 480.0), pos2(1360.0, 540.0)), strength: 8.0, pixelate: false }, Rgba::BLACK, 1.0));
    d.objs.push(mk(Kind::Blur { rect: Rect::from_min_max(pos2(1150.0, 680.0), pos2(1300.0, 740.0)), strength: 10.0, pixelate: true }, Rgba::BLACK, 1.0));
    // text frames, outline colours and see-through fills
    {
        let mut tb = Document::new(image::RgbaImage::from_pixel(1400, 520, image::Rgba([90, 140, 190, 255])), "text");
        let mut n = 100u64;
        for (i, fr) in TEXT_FRAMES.iter().enumerate() {
            n += 1;
            let mut st = TextStyle::plain(34.0, font.clone(), true, Some(Rgba([255, 255, 255, if i % 2 == 0 { 255 } else { 140 }])), i % 3 == 0);
            st.frame = Some(*fr); st.frame_color = colors[i % 5]; st.frame_w = 4.0;
            if i % 3 == 0 { st.outline_color = Some(Rgba([255, 204, 0, 255])); st.outline_w = 0.14; }
            let x = if i % 2 == 0 { 320.0 } else { 20.0 } + (i % 4) as f32 * 340.0; let y = 60.0 + (i / 4) as f32 * 230.0;
            tb.objs.push(Obj { id: n, kind: Kind::Text { pos: pos2(x, y), text: if i % 2 == 0 { "مرحبا لمحة".into() } else { "Hello Lamha".into() }, style: st }, color: Rgba([20, 20, 20, 255]), width: 1.0, dashed: false, shadow: false, opacity: 1.0, rot: 0.0 });
        }
        // alignment, spacing, glow, shadow, gradient, tails
        let mut fxs = Document::new(image::RgbaImage::from_pixel(1400, 700, image::Rgba([40, 44, 60, 255])), "fx");
        let items: Vec<(TextFx, Option<ShapeKind>, &str)> = vec![
            (TextFx { effect: 1, ..Default::default() }, None, "Glow توهج"),
            (TextFx { effect: 2, effect_color: Rgba([0, 200, 255, 255]), ..Default::default() }, None, "Shadow ظل"),
            (TextFx { gradient: Some(Rgba([255, 59, 48, 255])), ..Default::default() }, None, "Gradient تدرج"),
            (TextFx { letter: 0.3, ..Default::default() }, None, "Spaced out"),
            (TextFx { align: 2, line: 1.6, ..Default::default() }, None, "سطر أول\nالثاني في الوسط أطول"),
            (TextFx { tail: 1, ..Default::default() }, Some(ShapeKind::Bubble), "Tail right"),
            (TextFx { tail: 2, ..Default::default() }, Some(ShapeKind::Bubble), "Tail top left"),
            (TextFx { tail: 3, ..Default::default() }, Some(ShapeKind::RoundBubble), "Top right"),
        ];
        for (i, (fx, fr, t)) in items.into_iter().enumerate() {
            let mut st = TextStyle::plain(40.0, font.clone(), true, fr.map(|_| Rgba::WHITE), false);
            st.fx = fx; st.frame = fr; st.frame_color = Rgba([0, 122, 255, 255]); st.frame_w = 4.0;
            let col = if fr.is_some() { Rgba([20, 20, 20, 255]) } else { Rgba([255, 255, 255, 255]) };
            let rtl = crate::text::is_rtl(t);
            let x = 60.0 + (i % 3) as f32 * 450.0 + if rtl { 380.0 } else { 0.0 }; let y = 50.0 + (i / 3) as f32 * 220.0;
            fxs.objs.push(Obj { id: 500 + i as u64, kind: Kind::Text { pos: pos2(x, y), text: t.replace("\\n", "\n"), style: st }, color: col, width: 1.0, dashed: false, shadow: false, opacity: 1.0, rot: 0.0 });
        }
        fxs.flatten().save(dir.join("text_fx.png")).map_err(|e| e.to_string())?;
        // printing to a picture: 4 per page with names, cut lines and header; and a 2 x 2 poster
        let a1 = fxs.flatten(); let a2 = tb.flatten();
        let imgs: Vec<(&image::RgbaImage, String)> = vec![(&a1, "effects".into()), (&a2, "frames".into()), (&a1, "again".into())];
        let sizes: Vec<(u32, u32)> = imgs.iter().map(|(i, _)| i.dimensions()).collect();
        let s = crate::print::PrintSettings { per_page: 4, captions: true, cut_lines: true, header_footer: true, ..Default::default() };
        let pages = crate::print::layout(&s, &sizes);
        crate::print::render_page(&s, &pages[0], &imgs, 60.0, 1, pages.len(), "Lamha test", "2027-01-01").save(dir.join("print_page.png")).map_err(|e| e.to_string())?;
        let sp = crate::print::PrintSettings { size: crate::print::SizeMode::Poster, landscape: true, ..Default::default() };
        let pp = crate::print::layout(&sp, &sizes[..1]);
        for (i, pg) in pp.iter().enumerate() { crate::print::render_page(&sp, pg, &imgs, 40.0, i + 1, pp.len(), "", "").save(dir.join(format!("poster_{}.png", i))).map_err(|e| e.to_string())?; }
        tb.flatten().save(dir.join("text_frames.png")).map_err(|e| e.to_string())?;
    }
    let flat = d.flatten();
    flat.save(dir.join("all_tools.png")).map_err(|e| e.to_string())?;
    // spotlight
    d.objs.push(mk(Kind::Spotlight { rect: Rect::from_min_max(pos2(1090.0, 20.0), pos2(1590.0, 360.0)), ellipse: false, dim: 0.55 }, Rgba::BLACK, 1.0));
    d.flatten().save(dir.join("spotlight.png")).map_err(|e| e.to_string())?;
    // PDF with two pages
    let small = crate::ops::resize(&flat, 800, 500);
    crate::pdf::write_pdf(&dir.join("pages.pdf"), &[&flat, &small]).map_err(|e| e.to_string())?;
    // colour removal and resize keep working
    let removed = crate::ops::remove_colors(&flat, Some(Rect::from_min_max(pos2(0.0, 0.0), pos2(800.0, 1000.0))), &[Rgba([245, 246, 250, 255])], 3.0, 10.0);
    removed.save(dir.join("colour_removed.png")).map_err(|e| e.to_string())?;
    d.resize_to(800, 500);
    d.flatten().save(dir.join("resized.png")).map_err(|e| e.to_string())?;
    Ok(())
}
