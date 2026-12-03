//! Voxa in other languages (1.38.0+): `t!("English text")` is the text in the chosen
//! language (Options ▸ Application ▸ Language). The translations live in the voxa-proto
//! crate (`i18n/<code>.json`), shared with Voxa Server Manager and the web page.

use std::sync::Arc;

/// The translation of an English text literal.
macro_rules! t {
    ($s:literal) => {
        voxa_proto::i18n::tr($s)
    };
}
pub(crate) use t;

/// An English text to translate where it is shown (`voxa_proto::i18n::tr`), e.g. in a
/// `const`: it only marks the text for the translation files.
#[allow(unused_macros)]
macro_rules! k {
    ($s:literal) => {
        $s
    };
}
#[allow(unused_imports)]
pub(crate) use k;

/// A translated `format!`: `tf!("{} of {}", a, b; name = name)` (positional values, then
/// the `{name}` ones after a `;`).
macro_rules! tf {
    ($s:literal $(, $a:expr)* $(; $($k:ident = $v:expr),* )? $(,)?) => {
        voxa_proto::i18n::fill(voxa_proto::i18n::tr($s), &[$(&$a as &dyn std::fmt::Display),*], &[$($((stringify!($k), &$v as &dyn std::fmt::Display)),*)?])
    };
}
pub(crate) use tf;

/// The language to use: the one chosen in Options, or the system's.
pub fn chosen(setting: Option<&str>) -> String {
    match setting.filter(|s| !s.is_empty()) {
        Some(code) => voxa_proto::i18n::lang(code).map(|l| l.code).unwrap_or("en").to_string(),
        None => voxa_proto::i18n::from_locale(&system_locale()).to_string(),
    }
}

/// Switches the language (and the font for its letters).
pub fn apply(code: &str, ctx: &egui::Context) {
    let rtl = voxa_proto::i18n::lang(code).is_some_and(|l| l.rtl);
    if rtl {
        voxa_proto::i18n::set_language(code, Some(shape));
    } else {
        voxa_proto::i18n::set_language(code, None);
    }
    crate::ui::install_fonts(ctx);
}

/// A message from the server, in the chosen language when it is one Voxa knows.
pub fn server_text(s: &str) -> String {
    match voxa_proto::i18n::tr_str(s) {
        Some(t) => t.to_string(),
        None => s.to_string(),
    }
}

/// A text for Android itself to show (a notification), in the chosen language. Android
/// lays out right-to-left text on its own, so it gets the text as it is in the translation
/// file: what `t!` gives is reordered for Voxa's own drawing.
#[cfg(target_os = "android")]
pub fn system_text(english: &'static str) -> String {
    let code = voxa_proto::i18n::current();
    if !voxa_proto::i18n::lang(code).is_some_and(|l| l.rtl) {
        return voxa_proto::i18n::tr(english).to_string();
    }
    // The few texts asked for are kept, so the file is only read once for each.
    static PLAIN: parking_lot::Mutex<(&str, Vec<(&str, String)>)> = parking_lot::Mutex::new(("", Vec::new()));
    let mut plain = PLAIN.lock();
    if plain.0 != code {
        *plain = (code, Vec::new());
    }
    if let Some((_, text)) = plain.1.iter().find(|(k, _)| *k == english) {
        return text.clone();
    }
    let text = file_text(code, english).unwrap_or_else(|| english.to_string());
    plain.1.push((english, text.clone()));
    text
}

/// The translation of a text as it is written in a language's file.
#[cfg(any(target_os = "android", test))]
fn file_text(code: &str, english: &str) -> Option<String> {
    voxa_proto::i18n::json(code).map(voxa_proto::i18n::parse).and_then(|mut texts| texts.remove(english))
}

/// Right-to-left text (Arabic, Persian, Urdu) prepared for egui's left-to-right run layout:
/// `unicode-bidi` puts runs in visual left-to-right order, and within each RTL run words
/// are ordered right-to-left while keeping each Arabic word's characters in logical order
/// so egui's HarfBuzz shaper (`harfrust`) joins letters and renders each word RTL.
pub fn shape(s: &str) -> String {
    s.split('\n').map(shape_line).collect::<Vec<_>>().join("\n")
}

fn is_arabic_script(c: char) -> bool {
    matches!(c, '\u{0600}'..='\u{06FF}' | '\u{0750}'..='\u{077F}' | '\u{08A0}'..='\u{08FF}')
}

fn mirror_bracket(c: char) -> char {
    match c {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '<' => '>',
        '>' => '<',
        _ => c,
    }
}

fn reverse_rtl_chunks(run: &str) -> String {
    let mut chunks: Vec<String> = Vec::new();
    let mut chars = run.chars().peekable();
    while let Some(c) = chars.next() {
        if is_arabic_script(c) {
            let mut word = String::new();
            word.push(c);
            while let Some(&n) = chars.peek() {
                if is_arabic_script(n) {
                    word.push(chars.next().unwrap());
                } else {
                    break;
                }
            }
            chunks.push(word);
        } else {
            // Keep trailing variation selectors / ZWJ / combining marks attached to their base.
            let mut item = String::new();
            item.push(mirror_bracket(c));
            while let Some(&n) = chars.peek() {
                if matches!(n, '\u{FE00}'..='\u{FE0F}' | '\u{200D}' | '\u{0300}'..='\u{036F}') {
                    item.push(chars.next().unwrap());
                    if n == '\u{200D}' {
                        if let Some(next) = chars.next() {
                            item.push(next);
                        }
                    }
                } else {
                    break;
                }
            }
            chunks.push(item);
        }
    }
    chunks.reverse();
    chunks.concat()
}

fn shape_line(line: &str) -> String {
    let info = unicode_bidi::BidiInfo::new(line, Some(unicode_bidi::Level::rtl()));
    let Some(para) = info.paragraphs.first() else {
        return line.to_string();
    };
    let (levels, runs) = info.visual_runs(para, para.range.clone());
    let mut out = String::with_capacity(line.len());
    for run in runs {
        let slice = &line[run.clone()];
        if levels[run.start].is_rtl() {
            out.push_str(&reverse_rtl_chunks(slice));
        } else {
            out.push_str(slice);
        }
    }
    out
}

/// On-demand system font provider for egui: loads a script's system font the first time a
/// character from that script appears (e.g. when opening the Language picker or reading
/// chat in another script).
pub fn script_font_provider(families: Vec<egui::FontFamily>) -> Arc<dyn egui::FontProvider> {
    use egui::epaint::text::{FallbackRequest, FontInsert, FontPriority, InsertFontFamily};
    Arc::new(move |req: &FallbackRequest<'_>| {
        let c = req.cluster.chars().next()?;
        let (name, bytes, index) = voxa_proto::i18n::fallback_font_for_char(c)?;
        let fams = families.iter().cloned().map(|family| InsertFontFamily { family, priority: FontPriority::Lowest }).collect();
        Some(FontInsert::new(name, egui::FontData::from_blob(bytes, index), fams))
    })
}

/// Paints a small 3:2 flag icon for a language code inside `rect`.
pub fn paint_flag(painter: &egui::Painter, rect: egui::Rect, code: &str) {
    use egui::{Color32, CornerRadius, Pos2, Rect, Shape, Stroke};
    use voxa_proto::flags::{flag, star_points, FlagShape};

    let p = painter.with_clip_rect(rect);
    let pt = |x: f32, y: f32| Pos2::new(rect.left() + x * rect.width(), rect.top() + y * rect.height());
    let col = |[r, g, b]: [u8; 3]| Color32::from_rgb(r, g, b);
    let aspect = if rect.height() > 0.0 { rect.width() / rect.height() } else { 1.5 };

    for shape in flag(code) {
        match *shape {
            FlagShape::Rect(x, y, w, h, rgb) => {
                p.rect_filled(Rect::from_min_max(pt(x, y), pt(x + w, y + h)), CornerRadius::ZERO, col(rgb));
            }
            FlagShape::Poly(pts, rgb) => {
                let mapped: Vec<Pos2> = pts.iter().map(|&(x, y)| pt(x, y)).collect();
                p.add(Shape::convex_polygon(mapped, col(rgb), Stroke::NONE));
            }
            FlagShape::Circle(cx, cy, r, rgb) => {
                p.circle_filled(pt(cx, cy), r * rect.height(), col(rgb));
            }
            FlagShape::Star(cx, cy, r, rgb) => {
                let c = col(rgb);
                let center = pt(cx, cy);
                let v = star_points(cx, cy, r, aspect);
                for k in 0..5 {
                    let kite = vec![center, pt(v[(2 * k + 9) % 10].0, v[(2 * k + 9) % 10].1), pt(v[2 * k].0, v[2 * k].1), pt(v[2 * k + 1].0, v[2 * k + 1].1)];
                    p.add(Shape::convex_polygon(kite, c, Stroke::NONE));
                }
            }
        }
    }
    painter.rect_stroke(rect, CornerRadius::same(1), Stroke::new(1.0, Color32::from_rgba_unmultiplied(128, 128, 128, 110)), egui::StrokeKind::Inside);
}

/// An egui `Atom` that draws the flag icon for `code` (used in the Language picker).
pub fn flag_atom(code: &'static str) -> egui::Atom<'static> {
    egui::Atom::paint(egui::vec2(21.0, 14.0), move |ui, args| {
        paint_flag(ui.painter(), args.rect, code);
    })
}

/// The system's language, like `de-DE`.
#[cfg(windows)]
pub fn system_locale() -> String {
    use windows::Win32::Globalization::GetUserDefaultLocaleName;
    let mut buf = [0u16; 85];
    // SAFETY: the buffer is LOCALE_NAME_MAX_LENGTH long, as the call expects.
    let n = unsafe { GetUserDefaultLocaleName(&mut buf) };
    if n > 1 {
        String::from_utf16_lossy(&buf[..n as usize - 1])
    } else {
        "en".into()
    }
}

/// Android: the system's language from its properties.
#[cfg(target_os = "android")]
pub fn system_locale() -> String {
    for prop in ["persist.sys.locale", "ro.product.locale", "persist.sys.language"] {
        if let Ok(out) = std::process::Command::new("/system/bin/getprop").arg(prop).output() {
            let v = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !v.is_empty() {
                return v;
            }
        }
    }
    "en".into()
}

#[cfg(not(any(windows, target_os = "android")))]
pub fn system_locale() -> String {
    std::env::var("LANG").unwrap_or_else(|_| "en".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rtl_reorders_words_and_keeps_harfbuzz_logical_words() {
        // Single Arabic word stays in logical order (harfrust shapes & reverses it RTL).
        assert_eq!(shape("العربية"), "العربية");
        // Multiple Arabic words reverse word order so LTR run layout reads RTL.
        assert_eq!(shape("إظهار الطوابع الزمنية"), "الزمنية الطوابع إظهار");
        // Mixed Arabic + Latin: Latin stays LTR on the left, Arabic words read RTL from the right.
        assert_eq!(shape("مرحباً بك في Voxa Server"), "Voxa Server في بك مرحباً");
        // Brackets mirror inside RTL runs.
        assert_eq!(shape("النافذة (×)"), "(×) النافذة");
        // Pure Latin / numbers keep their order.
        assert_eq!(shape("Voxa 1.38"), "Voxa 1.38");
    }

    /// What Android shows (the notification of Voxa in the background) must be the text of
    /// the file: the reordered copy would read backwards there.
    #[test]
    fn texts_for_the_system_keep_their_reading_order() {
        for l in voxa_proto::i18n::LANGS.iter().filter(|l| l.rtl) {
            for key in ["📶 Voice Connected", "🌐 Connected", "Not in a channel / {srv}", "Disconnect", "Voice"] {
                let text = file_text(l.code, key).unwrap_or_else(|| panic!("{}: no text for {key:?}", l.code));
                assert!(text.chars().any(is_arabic_script), "{}: {key:?} is not translated", l.code);
            }
            let title = file_text(l.code, "📶 Voice Connected").unwrap();
            assert_ne!(shape(&title), title, "{}: the drawing copy differs, so it is not the one to hand over", l.code);
        }
        assert_eq!(file_text("de", "Disconnect").as_deref(), Some("Trennen"));
        assert_eq!(file_text("en", "Disconnect"), None);
    }
}
