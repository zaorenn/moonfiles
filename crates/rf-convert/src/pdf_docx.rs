//! A PDF into a Word document one can go on writing in. A PDF knows no paragraphs, columns or tables, only where each letter and each
//! line stands, so they are found again here: letters become lines, lines paragraphs (with their font, size, colour, alignment and
//! distance), ruled lines become real tables, columns stand side by side, pictures stay where they were, and every page keeps its size.
//!
//! What cannot be text (a chart made of curves, a logo, a picture in a form Word does not know) is asked of the caller as a picture of
//! that part of the page ([`Drawer`]), so it looks as it did. What was not kept is said in the notes.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use anyhow::Context as _;
use lopdf::content::Content;
use lopdf::{Dictionary, Document as Pdf, Object, ObjectId};

/// Draws a part of a page (page from 0; left, top, right, bottom in points from the page's top left corner) as a PNG of about the given
/// number of pixels wide. `None`: it cannot be drawn.
pub type Drawer<'a> = dyn Fn(u32, [f32; 4], u32) -> Option<Vec<u8>> + 'a;

/// A page with more operations than this is a map or a technical drawing: it is kept as a picture.
const MAX_OPS: usize = 400_000;

type M = [f32; 6];

fn mul(a: M, b: M) -> M {
    [a[0] * b[0] + a[1] * b[2], a[0] * b[1] + a[1] * b[3], a[2] * b[0] + a[3] * b[2], a[2] * b[1] + a[3] * b[3], a[4] * b[0] + a[5] * b[2] + b[4], a[4] * b[1] + a[5] * b[3] + b[5]]
}

fn at(m: &M, x: f32, y: f32) -> (f32, f32) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Rect {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
}

impl Rect {
    fn of(points: &[(f32, f32)]) -> Rect {
        let mut r = Rect { x0: f32::MAX, y0: f32::MAX, x1: f32::MIN, y1: f32::MIN };
        for &(x, y) in points {
            r = Rect { x0: r.x0.min(x), y0: r.y0.min(y), x1: r.x1.max(x), y1: r.y1.max(y) };
        }
        r
    }
    fn w(&self) -> f32 {
        self.x1 - self.x0
    }
    fn h(&self) -> f32 {
        self.y1 - self.y0
    }
    fn mid(&self) -> (f32, f32) {
        ((self.x0 + self.x1) / 2.0, (self.y0 + self.y1) / 2.0)
    }
    fn has(&self, (x, y): (f32, f32)) -> bool {
        x >= self.x0 && x <= self.x1 && y >= self.y0 && y <= self.y1
    }
    fn with(&self, o: &Rect) -> Rect {
        Rect { x0: self.x0.min(o.x0), y0: self.y0.min(o.y0), x1: self.x1.max(o.x1), y1: self.y1.max(o.y1) }
    }
    fn near(&self, o: &Rect, by: f32) -> bool {
        self.x0 - by <= o.x1 && o.x0 - by <= self.x1 && self.y0 - by <= o.y1 && o.y0 - by <= self.y1
    }
}

/// How a run of letters looks.
#[derive(Clone, Debug, PartialEq)]
struct Look {
    font: String,
    bold: bool,
    italic: bool,
    size: f32,
    color: [u8; 3],
    under: bool,
    /// 1 raised, -1 lowered.
    raised: i8,
    /// Letters set apart on purpose (a heading in small capitals), in twentieths of a point.
    spread: i32,
}

struct Letter {
    text: String,
    x: f32,
    y: f32,
    w: f32,
    font: usize,
    size: f32,
    color: [u8; 3],
    seq: usize,
}

/// A piece of one line: letters with no wide gap between them.
#[derive(Clone, Debug)]
struct Seg {
    r: Rect,
    /// The baseline.
    y: f32,
    size: f32,
    runs: Vec<(String, Look)>,
    fill: Option<[u8; 3]>,
}

impl Seg {
    fn text(&self) -> String {
        self.runs.iter().map(|r| r.0.as_str()).collect()
    }
    fn first_word(&self) -> f32 {
        let t = self.text();
        let all = t.chars().count().max(1) as f32;
        let word = t.split(' ').find(|w| !w.is_empty()).map_or(0, |w| w.chars().count()) as f32;
        self.r.w() * word / all
    }
}

struct Pic {
    data: Vec<u8>,
    ext: &'static str,
    behind: bool,
}

struct Cell {
    row: usize,
    col: usize,
    rows: usize,
    cols: usize,
    fill: Option<[u8; 3]>,
    /// top, left, bottom, right: the line there, its colour and width
    lines: [Option<([u8; 3], f32)>; 4],
    items: Vec<Item>,
}

struct Grid {
    xs: Vec<f32>,
    ys: Vec<f32>,
    cells: Vec<Cell>,
}

enum What {
    Text(Seg),
    Picture(Pic),
    Table(Grid),
    Rule([u8; 3], f32),
}

struct Item {
    r: Rect,
    what: What,
}

struct Font {
    name: String,
    bold: bool,
    italic: bool,
    wide: bool,
    widths: HashMap<u32, f32>,
    missing: f32,
    text: HashMap<u32, String>,
    type3: Option<f32>,
}

#[derive(Clone, Copy)]
struct Line {
    /// Whether it lies (else it stands).
    lies: bool,
    at: f32,
    from: f32,
    to: f32,
    width: f32,
    color: [u8; 3],
    used: bool,
}

struct Fill {
    r: Rect,
    color: [u8; 3],
    seq: usize,
}

struct Drawn {
    r: Rect,
    color: Option<[u8; 3]>,
    seq: usize,
    n: usize,
}

struct Shown {
    r: Rect,
    id: Option<ObjectId>,
    upright: bool,
    seq: usize,
}

#[derive(Default)]
struct Page {
    w: f32,
    h: f32,
    letters: Vec<Letter>,
    lines: Vec<Line>,
    fills: Vec<Fill>,
    drawn: Vec<Drawn>,
    shown: Vec<Shown>,
    seq: usize,
    turned: usize,
    hidden: usize,
    ops: usize,
}

#[derive(Clone)]
struct State {
    ctm: M,
    fill: [u8; 3],
    stroke: [u8; 3],
    /// How the colours of the fill and the stroke are named: true when one number is ink (a spot colour), not light.
    ink: (bool, bool),
    line: f32,
    font: Option<usize>,
    size: f32,
    tc: f32,
    tw: f32,
    tz: f32,
    tl: f32,
    ts: f32,
    tr: i64,
}

fn num(o: &Object) -> f32 {
    o.as_float().unwrap_or(0.0)
}

fn color(v: &[f32], ink: bool) -> Option<[u8; 3]> {
    let b = |f: f32| (f.clamp(0.0, 1.0) * 255.0).round() as u8;
    Some(match v {
        [g] => {
            let g = if ink { 1.0 - g } else { *g };
            [b(g); 3]
        }
        [r, g, bl] => [b(*r), b(*g), b(*bl)],
        [c, m, y, k] => [b((1.0 - c) * (1.0 - k)), b((1.0 - m) * (1.0 - k)), b((1.0 - y) * (1.0 - k))],
        _ => return None,
    })
}

/// "ABCDEF+TimesNewRomanPS-BoldItalicMT" as Word names it, and whether the name says bold and italic.
fn font_name(raw: &str) -> (String, bool, bool) {
    let name = match raw.split_once('+') {
        Some((tag, rest)) if tag.len() == 6 && tag.bytes().all(|b| b.is_ascii_uppercase()) => rest,
        _ => raw,
    };
    let low = name.to_lowercase();
    // (TeX's own names say it shorter: NimbusRomNo9L-MediItal, CMBX10, CMTI10)
    let bold = ["bold", "black", "heavy", "semibold", "demi", "cmbx", "sfbx"].iter().any(|w| low.contains(w)) || low.ends_with(",b") || low.contains("medi") && !low.contains("medium");
    let italic = ["italic", "oblique", "-ital", "ital", "cmti", "cmsl", "sfti"].iter().any(|w| low.contains(w)) && !low.contains("digital") && !low.contains("capital");
    let base = name.split([',', '-']).next().unwrap_or(name);
    let flat: String = base.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    let known = [
        ("timesnewroman", "Times New Roman"),
        ("times", "Times New Roman"),
        ("nimbusrom", "Times New Roman"),
        ("arialnarrow", "Arial Narrow"),
        ("arialblack", "Arial Black"),
        ("arial", "Arial"),
        ("helvetica", "Arial"),
        ("nimbussan", "Arial"),
        ("couriernew", "Courier New"),
        ("courier", "Courier New"),
        ("nimbusmon", "Courier New"),
        ("cmtt", "Courier New"),
        ("sftt", "Courier New"),
        ("cmss", "Arial"),
        ("cambriamath", "Cambria Math"),
        ("segoeuisemibold", "Segoe UI Semibold"),
        ("segoeui", "Segoe UI"),
        ("cmmi", "Cambria Math"),
        ("cmsy", "Cambria Math"),
        ("cmr", "Cambria"),
        ("cmb", "Cambria"),
        ("cmti", "Cambria"),
        ("cmsl", "Cambria"),
        ("cmcsc", "Cambria"),
        ("sfrm", "Cambria"),
    ];
    if let Some((_, n)) = known.iter().find(|(k, _)| flat.starts_with(k)) {
        return (n.to_string(), bold, italic);
    }
    // "OpenSans" is "Open Sans"
    let mut out = String::new();
    let mut before = ' ';
    for c in base.replace('_', " ").chars() {
        if c.is_uppercase() && before.is_lowercase() {
            out.push(' ');
        }
        out.push(c);
        before = c;
    }
    for tail in [" MT", "MT", " PS", "PS", " Regular", " Bold", " Italic", " Bold Italic"] {
        if let Some(s) = out.strip_suffix(tail) {
            out = s.to_string();
        }
    }
    (if out.trim().is_empty() { "Calibri".into() } else { out.trim().to_string() }, bold, italic)
}

fn get<'a>(pdf: &'a Pdf, d: &'a Dictionary, key: &[u8]) -> Option<&'a Object> {
    d.get(key).ok().and_then(|o| pdf.dereference(o).ok()).map(|(_, o)| o)
}

fn dict<'a>(pdf: &'a Pdf, d: &'a Dictionary, key: &[u8]) -> Option<&'a Dictionary> {
    match get(pdf, d, key)? {
        Object::Dictionary(d) => Some(d),
        Object::Stream(s) => Some(&s.dict),
        _ => None,
    }
}

/// The table "this code is this text" of a font of one-byte codes (`beginbfchar`, `beginbfrange`).
fn to_unicode(cmap: &[u8]) -> Vec<(u32, String)> {
    #[derive(Clone, Copy)]
    enum T<'a> {
        Hex(&'a str),
        Word(&'a str),
    }
    let all = String::from_utf8_lossy(cmap);
    let mut tokens = Vec::new();
    let mut rest: &str = &all;
    loop {
        rest = rest.trim_start();
        let Some(c) = rest.chars().next() else { break };
        let cut = match c {
            '<' if !rest.starts_with("<<") => {
                let Some(end) = rest.find('>') else { break };
                tokens.push(T::Hex(&rest[1..end]));
                end + 1
            }
            '[' | ']' => {
                tokens.push(T::Word(&rest[..1]));
                1
            }
            _ => {
                let end = rest[c.len_utf8()..].find(|c: char| c.is_whitespace() || matches!(c, '<' | '[' | ']')).map_or(rest.len(), |i| i + c.len_utf8());
                tokens.push(T::Word(&rest[..end]));
                end
            }
        };
        rest = &rest[cut..];
    }
    let units = |h: &str| -> Vec<u16> {
        let h: Vec<u8> = h.bytes().filter(u8::is_ascii_hexdigit).collect();
        h.chunks(4).filter_map(|c| u16::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok()).collect()
    };
    let code = |h: &str| u32::from_str_radix(h.trim(), 16).ok().filter(|c| *c < 256);
    let mut out = Vec::new();
    let mut put = |c: u32, u: &[u16]| {
        let s: String = String::from_utf16_lossy(u);
        if !s.is_empty() && !s.contains(['\0', '\u{FFFD}']) {
            out.push((c, s));
        }
    };
    let mut i = 0;
    let mut range = None;
    while i < tokens.len() {
        match tokens[i] {
            T::Word("beginbfchar") => range = Some(false),
            T::Word("beginbfrange") => range = Some(true),
            T::Word("endbfchar" | "endbfrange") => range = None,
            T::Hex(a) if range == Some(false) => {
                if let (Some(c), Some(T::Hex(b))) = (code(a), tokens.get(i + 1)) {
                    put(c, &units(b));
                }
                i += 1;
            }
            T::Hex(a) if range == Some(true) => {
                let Some(T::Hex(b)) = tokens.get(i + 1) else { break };
                let (from, to) = (code(a), code(b));
                i += 2;
                match tokens.get(i) {
                    Some(T::Hex(u)) => {
                        let mut u = units(u);
                        for c in from.into_iter().flat_map(|f| f..=to.unwrap_or(f)) {
                            put(c, &u);
                            if let Some(l) = u.last_mut() {
                                *l = l.wrapping_add(1);
                            }
                        }
                    }
                    Some(T::Word("[")) => {
                        let mut c = from.unwrap_or(256);
                        while let Some(T::Hex(u)) = tokens.get(i + 1) {
                            if c < 256 {
                                put(c, &units(u));
                            }
                            c += 1;
                            i += 1;
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        i += 1;
    }
    out
}

fn read_font(pdf: &Pdf, f: &Dictionary) -> Font {
    let name_of = |d: &Dictionary| get(pdf, d, b"BaseFont").and_then(|o| o.as_name().ok()).map(|n| String::from_utf8_lossy(n).into_owned()).unwrap_or_default();
    let sub = get(pdf, f, b"Subtype").and_then(|o| o.as_name().ok()).unwrap_or(b"");
    let wide = sub == b"Type0";
    let inner = if wide { get(pdf, f, b"DescendantFonts").and_then(|o| o.as_array().ok()).and_then(|a| a.first()).and_then(|o| pdf.dereference(o).ok()).and_then(|(_, o)| o.as_dict().ok()) } else { Some(f) };
    let desc = inner.and_then(|d| dict(pdf, d, b"FontDescriptor"));
    let raw = name_of(f);
    let (name, mut bold, mut italic) = font_name(&raw);
    let mut missing = if wide { 1000.0 } else { 500.0 };
    if let Some(d) = desc {
        let flags = get(pdf, d, b"Flags").and_then(|o| o.as_i64().ok()).unwrap_or(0);
        bold |= flags & (1 << 18) != 0 || get(pdf, d, b"FontWeight").map(num).is_some_and(|w| w >= 600.0);
        italic |= flags & (1 << 6) != 0;
        if let Some(w) = get(pdf, d, b"MissingWidth").map(num).filter(|w| *w > 0.0) {
            missing = w;
        }
    }
    let mut widths = HashMap::new();
    if wide {
        if let Some(d) = inner {
            if let Some(w) = get(pdf, d, b"DW").map(num) {
                missing = w;
            }
            if let Some(a) = get(pdf, d, b"W").and_then(|o| o.as_array().ok()) {
                let val = |o: &Object| pdf.dereference(o).map(|(_, o)| num(o)).unwrap_or(0.0);
                let mut i = 0;
                while i + 1 < a.len() {
                    let first = val(&a[i]) as u32;
                    match pdf.dereference(&a[i + 1]).map(|(_, o)| o) {
                        Ok(Object::Array(list)) => {
                            for (k, w) in list.iter().enumerate() {
                                widths.insert(first + k as u32, val(w));
                            }
                            i += 2;
                        }
                        _ if i + 2 < a.len() => {
                            let (last, w) = (val(&a[i + 1]) as u32, val(&a[i + 2]));
                            for c in first..=last.min(first.saturating_add(65_535)) {
                                widths.insert(c, w);
                            }
                            i += 3;
                        }
                        _ => break,
                    }
                }
            }
        }
    } else {
        let first = get(pdf, f, b"FirstChar").map(num).unwrap_or(0.0) as u32;
        if let Some(a) = get(pdf, f, b"Widths").and_then(|o| o.as_array().ok()) {
            for (k, w) in a.iter().enumerate() {
                widths.insert(first + k as u32, pdf.dereference(w).map(|(_, o)| num(o)).unwrap_or(0.0));
            }
        }
    }
    let type3 = (sub == b"Type3").then(|| get(pdf, f, b"FontMatrix").and_then(|o| o.as_array().ok()).and_then(|a| a.first()).map(num).unwrap_or(0.001));
    let mut text = HashMap::new();
    let enc = f.get_font_encoding(pdf).ok();
    let codes: Vec<u32> = if wide { widths.keys().copied().collect() } else { (0..256).collect() };
    let put = |text: &mut HashMap<u32, String>, code: u32| {
        let bytes = if wide { vec![(code >> 8) as u8, code as u8] } else { vec![code as u8] };
        if let Some(s) = enc.as_ref().and_then(|e| e.bytes_to_string(&bytes).ok()).filter(|s| !s.is_empty() && !s.contains('\u{FFFD}') && !s.contains('\0')) {
            text.insert(code, s);
        }
    };
    codes.into_iter().for_each(|c| put(&mut text, c));
    // what the file itself says the codes mean goes before the encoding, which may name the shapes only
    if !wide && let Some(told) = get(pdf, f, b"ToUnicode").and_then(|o| o.as_stream().ok()).and_then(|s| s.get_plain_content().ok()) {
        text.extend(to_unicode(&told));
    }
    if wide {
        // (codes with the usual width are not in the list of widths)
        (0..=0xFFFFu32).filter(|c| !widths.contains_key(c)).for_each(|c| put(&mut text, c));
        // no table of what the codes mean: the font inside the file knows which letter each of its shapes is
        if dict(pdf, f, b"ToUnicode").is_none() {
            text.clear();
            let file = desc.and_then(|d| get(pdf, d, b"FontFile2").or_else(|| get(pdf, d, b"FontFile3"))).and_then(|o| o.as_stream().ok()).and_then(|s| s.get_plain_content().ok());
            if let Some(face) = file.as_deref().and_then(|b| ttf_parser::Face::parse(b, 0).ok()) {
                for t in face.tables().cmap.iter().flat_map(|c| c.subtables).filter(|t| t.is_unicode()) {
                    t.codepoints(|c| {
                        if let (Some(g), Some(ch)) = (t.glyph_index(c), char::from_u32(c)) {
                            text.entry(g.0 as u32).or_insert_with(|| ch.to_string());
                        }
                    });
                }
            }
        }
    } else if widths.is_empty() {
        // one of the fourteen fonts every reader brings: about the widths of its letters
        let mono = name.starts_with("Courier");
        for c in 32..256u32 {
            let ch = text.get(&c).and_then(|s| s.chars().next()).unwrap_or(' ');
            let w = match ch {
                _ if mono => 600.0,
                'i' | 'j' | 'l' | 'ı' | '.' | ',' | '\'' | '|' | ' ' | '!' | ':' | ';' | 'I' | 'İ' | 't' | 'f' | '/' => 278.0,
                'r' | '-' | '(' | ')' => 333.0,
                'm' | 'M' => 833.0,
                'W' => 944.0,
                'w' => 722.0,
                c if c.is_uppercase() => 690.0,
                'c' | 'k' | 's' | 'v' | 'x' | 'y' | 'z' | 'ç' | 'ş' => 500.0,
                _ => 556.0,
            };
            widths.insert(c, w);
        }
    }
    Font { name, bold, italic, wide, widths, missing, text, type3 }
}

/// Everything the pages' content has asked for once: fonts are read a single time for the whole file.
struct Reader<'a> {
    pdf: &'a Pdf,
    fonts: Vec<Font>,
    by_id: HashMap<ObjectId, usize>,
}

impl<'a> Reader<'a> {
    fn font(&mut self, res: &[&'a Dictionary], name: &[u8]) -> Option<usize> {
        let pdf = self.pdf;
        for r in res {
            let Some(fonts) = dict(pdf, r, b"Font") else { continue };
            let Ok(o) = fonts.get(name) else { continue };
            let id = o.as_reference().ok();
            if let Some(i) = id.and_then(|id| self.by_id.get(&id)) {
                return Some(*i);
            }
            let d = pdf.dereference(o).ok().and_then(|(_, o)| o.as_dict().ok())?;
            self.fonts.push(read_font(pdf, d));
            let i = self.fonts.len() - 1;
            if let Some(id) = id {
                self.by_id.insert(id, i);
            }
            return Some(i);
        }
        None
    }

    fn show(&self, page: &mut Page, st: &State, tm: &mut M, bytes: &[u8]) {
        let Some(font) = st.font.map(|f| &self.fonts[f]) else { return };
        let step = if font.wide { 2 } else { 1 };
        for c in bytes.chunks(step) {
            let code = c.iter().fold(0u32, |a, b| a << 8 | *b as u32);
            let unit = font.type3.unwrap_or(0.001);
            let w0 = font.widths.get(&code).copied().unwrap_or(font.missing) * unit;
            let trm = mul(mul([st.size * st.tz, 0.0, 0.0, st.size, 0.0, st.ts], *tm), st.ctm);
            let space = !font.wide && code == 32;
            let adv = (w0 * st.size + st.tc + if space { st.tw } else { 0.0 }) * st.tz;
            // (the page's own matrix turns the picture over: upright letters go right and up, which is down here)
            let size = (trm[2] * trm[2] + trm[3] * trm[3]).sqrt() * font.type3.map_or(1.0, |_| 1.0);
            let upright = trm[0] > 0.0 && trm[3] < 0.0 && trm[1].abs() < trm[0] * 0.05;
            page.seq += 1;
            if st.tr == 3 || st.tr == 7 {
                page.hidden += 1;
            } else if !upright {
                if size > 0.5 {
                    page.turned += 1;
                }
            } else if size > 0.5 && trm[4] > -50.0 && trm[4] < page.w + 50.0 && trm[5] > -20.0 && trm[5] < page.h + 20.0 {
                let text = font.text.get(&code).cloned().unwrap_or_else(|| if space { " ".into() } else { "\u{FFFD}".into() });
                page.letters.push(Letter { text, x: trm[4], y: trm[5], w: w0 * trm[0], font: st.font.unwrap_or(0) * 2 + usize::from(st.tr == 2), size, color: st.fill, seq: page.seq });
            }
            *tm = mul([1.0, 0.0, 0.0, 1.0, adv, 0.0], *tm);
        }
    }

    fn run(&mut self, page: &mut Page, content: &[u8], res: Vec<&'a Dictionary>, start: State, depth: u32) {
        let Ok(content) = Content::decode(content) else { return };
        let pdf = self.pdf;
        let mut st = start;
        let mut stack: Vec<State> = Vec::new();
        let (mut tm, mut tlm) = ([1.0, 0.0, 0.0, 1.0, 0.0, 0.0], [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        // the path being made: its pieces in the page's points, whether each one is a straight line along an edge of the paper
        let mut path: Vec<Vec<(f32, f32)>> = Vec::new();
        let mut curved = false;
        for op in &content.operations {
            page.ops += 1;
            if page.ops > MAX_OPS {
                return;
            }
            let v: Vec<f32> = op.operands.iter().map(num).collect();
            let a = |i: usize| v.get(i).copied().unwrap_or(0.0);
            match op.operator.as_str() {
                "q" if stack.len() < 256 => stack.push(st.clone()),
                "Q" => {
                    if let Some(s) = stack.pop() {
                        st = s;
                    }
                }
                "cm" if v.len() == 6 => st.ctm = mul([v[0], v[1], v[2], v[3], v[4], v[5]], st.ctm),
                "w" => st.line = a(0),
                "g" | "rg" | "k" => {
                    st.ink.0 = false;
                    st.fill = color(&v, false).unwrap_or(st.fill);
                }
                "G" | "RG" | "K" => {
                    st.ink.1 = false;
                    st.stroke = color(&v, false).unwrap_or(st.stroke);
                }
                "cs" | "CS" => {
                    let name = op.operands.first().and_then(|o| o.as_name().ok()).unwrap_or(b"");
                    let family = res.iter().find_map(|r| dict(pdf, r, b"ColorSpace").and_then(|d| get(pdf, d, name))).and_then(|o| match o {
                        Object::Array(a) => a.first().and_then(|n| n.as_name().ok()).map(<[u8]>::to_vec),
                        Object::Name(n) => Some(n.clone()),
                        _ => None,
                    });
                    let ink = matches!(family.as_deref(), Some(b"Separation" | b"DeviceN"));
                    if op.operator == "cs" {
                        (st.ink.0, st.fill) = (ink, [0; 3]);
                    } else {
                        (st.ink.1, st.stroke) = (ink, [0; 3]);
                    }
                }
                "sc" | "scn" if op.operands.iter().all(|o| o.as_float().is_ok()) => st.fill = color(&v, st.ink.0).unwrap_or(st.fill),
                "SC" | "SCN" if op.operands.iter().all(|o| o.as_float().is_ok()) => st.stroke = color(&v, st.ink.1).unwrap_or(st.stroke),
                "BT" => (tm, tlm) = ([1.0, 0.0, 0.0, 1.0, 0.0, 0.0], [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
                "Tf" => {
                    st.font = op.operands.first().and_then(|o| o.as_name().ok()).and_then(|n| self.font(&res, n));
                    st.size = a(1);
                }
                "Tc" => st.tc = a(0),
                "Tw" => st.tw = a(0),
                "Tz" => st.tz = a(0) / 100.0,
                "TL" => st.tl = a(0),
                "Ts" => st.ts = a(0),
                "Tr" => st.tr = a(0) as i64,
                "Td" | "TD" => {
                    if op.operator == "TD" {
                        st.tl = -a(1);
                    }
                    tlm = mul([1.0, 0.0, 0.0, 1.0, a(0), a(1)], tlm);
                    tm = tlm;
                }
                "Tm" if v.len() == 6 => {
                    tlm = [v[0], v[1], v[2], v[3], v[4], v[5]];
                    tm = tlm;
                }
                "T*" => {
                    tlm = mul([1.0, 0.0, 0.0, 1.0, 0.0, -st.tl], tlm);
                    tm = tlm;
                }
                "Tj" | "'" | "\"" => {
                    if op.operator != "Tj" {
                        if op.operator == "\"" {
                            (st.tw, st.tc) = (a(0), a(1));
                        }
                        tlm = mul([1.0, 0.0, 0.0, 1.0, 0.0, -st.tl], tlm);
                        tm = tlm;
                    }
                    if let Some(s) = op.operands.last().and_then(|o| o.as_str().ok()) {
                        self.show(page, &st, &mut tm, s);
                    }
                }
                "TJ" => {
                    for o in op.operands.first().and_then(|o| o.as_array().ok()).into_iter().flatten() {
                        match o {
                            Object::String(s, _) => self.show(page, &st, &mut tm, s),
                            other => tm = mul([1.0, 0.0, 0.0, 1.0, -num(other) / 1000.0 * st.size * st.tz, 0.0], tm),
                        }
                    }
                }
                "m" => path.push(vec![at(&st.ctm, a(0), a(1))]),
                "l" => {
                    if let Some(p) = path.last_mut() {
                        p.push(at(&st.ctm, a(0), a(1)));
                    }
                }
                "c" | "v" | "y" => {
                    curved = true;
                    if let Some(p) = path.last_mut() {
                        p.extend(v.chunks_exact(2).map(|c| at(&st.ctm, c[0], c[1])));
                    }
                }
                "h" => {
                    if let Some(p) = path.last_mut() {
                        let first = p[0];
                        p.push(first);
                    }
                }
                "re" => {
                    let (x, y, w, h) = (a(0), a(1), a(2), a(3));
                    path.push([(x, y), (x + w, y), (x + w, y + h), (x, y + h), (x, y)].iter().map(|p| at(&st.ctm, p.0, p.1)).collect());
                }
                "n" => {
                    path.clear();
                    curved = false;
                }
                "S" | "s" | "f" | "F" | "f*" | "B" | "B*" | "b" | "b*" => {
                    let (fill, stroke) = (!matches!(op.operator.as_str(), "S" | "s"), !matches!(op.operator.as_str(), "f" | "F" | "f*"));
                    let close = matches!(op.operator.as_str(), "s" | "b" | "b*");
                    page.seq += 1;
                    let width = st.line * (st.ctm[0] * st.ctm[3] - st.ctm[1] * st.ctm[2]).abs().sqrt();
                    paint(page, std::mem::take(&mut path), curved, close, fill.then_some(st.fill), stroke.then_some((st.stroke, width)));
                    curved = false;
                }
                "Do" => {
                    let Some(name) = op.operands.first().and_then(|o| o.as_name().ok()) else { continue };
                    let Some(o) = res.iter().find_map(|r| dict(pdf, r, b"XObject").and_then(|d| d.get(name).ok())) else { continue };
                    let id = o.as_reference().ok();
                    let Some(s) = pdf.dereference(o).ok().and_then(|(_, o)| o.as_stream().ok()) else { continue };
                    if get(pdf, &s.dict, b"Subtype").and_then(|o| o.as_name().ok()) == Some(b"Image") {
                        shown(page, &st, id);
                    } else if depth < 12 && let Ok(bytes) = s.get_plain_content() {
                        let mut inner = st.clone();
                        if let Some(m) = get(pdf, &s.dict, b"Matrix").and_then(|o| o.as_array().ok()).filter(|m| m.len() == 6) {
                            let m: Vec<f32> = m.iter().map(num).collect();
                            inner.ctm = mul([m[0], m[1], m[2], m[3], m[4], m[5]], inner.ctm);
                        }
                        let mut with = res.clone();
                        if let Some(r) = dict(pdf, &s.dict, b"Resources") {
                            with.insert(0, r);
                        }
                        self.run(page, &bytes, with, inner, depth + 1);
                    }
                }
                "BI" | "EI" => shown(page, &st, None),
                _ => {}
            }
        }
    }
}

fn shown(page: &mut Page, st: &State, id: Option<ObjectId>) {
    page.seq += 1;
    let r = Rect::of(&[at(&st.ctm, 0.0, 0.0), at(&st.ctm, 1.0, 0.0), at(&st.ctm, 0.0, 1.0), at(&st.ctm, 1.0, 1.0)]);
    // (inside the paper only; the rest is not seen)
    let r = Rect { x0: r.x0.max(0.0), y0: r.y0.max(0.0), x1: r.x1.min(page.w), y1: r.y1.min(page.h) };
    if r.w() >= 1.0 && r.h() >= 1.0 {
        let whole = at(&st.ctm, 0.0, 0.0).0 >= -1.0 && at(&st.ctm, 1.0, 1.0).0 <= page.w + 1.0 && at(&st.ctm, 1.0, 1.0).1 >= -1.0 && at(&st.ctm, 0.0, 0.0).1 <= page.h + 1.0;
        let upright = whole && st.ctm[0] > 0.0 && st.ctm[3] < 0.0 && st.ctm[1].abs() < 0.01 * st.ctm[0];
        page.shown.push(Shown { r, id, upright, seq: page.seq });
    }
}

fn paint(page: &mut Page, path: Vec<Vec<(f32, f32)>>, curved: bool, close: bool, fill: Option<[u8; 3]>, stroke: Option<([u8; 3], f32)>) {
    let seq = page.seq;
    let paper = Rect { x0: 0.0, y0: 0.0, x1: page.w, y1: page.h };
    for mut p in path {
        if p.len() < 2 {
            continue;
        }
        if close && p.first() != p.last() {
            let first = p[0];
            p.push(first);
        }
        let r = Rect::of(&p);
        if !r.near(&paper, 0.0) {
            continue;
        }
        let along = !curved && p.windows(2).all(|w| (w[0].0 - w[1].0).abs() < 0.3 || (w[0].1 - w[1].1).abs() < 0.3);
        if !along {
            page.drawn.push(Drawn { r, color: fill, seq, n: 1 });
            continue;
        }
        if let Some(color) = fill {
            if r.w().min(r.h()) <= 2.5 {
                let lies = r.w() >= r.h();
                let (a, from, to) = if lies { ((r.y0 + r.y1) / 2.0, r.x0, r.x1) } else { ((r.x0 + r.x1) / 2.0, r.y0, r.y1) };
                if to - from > 3.0 {
                    page.lines.push(Line { lies, at: a, from, to, width: r.w().min(r.h()).max(0.25), color, used: false });
                }
            } else {
                page.fills.push(Fill { r, color, seq });
            }
        }
        if let Some((color, width)) = stroke {
            for w in p.windows(2) {
                let (a, b) = (w[0], w[1]);
                let lies = (a.1 - b.1).abs() < 0.3;
                let (at, from, to) = if lies { (a.1, a.0.min(b.0), a.0.max(b.0)) } else { (a.0, a.1.min(b.1), a.1.max(b.1)) };
                if to - from > 3.0 && color != [255; 3] {
                    page.lines.push(Line { lies, at, from, to, width: width.max(0.25), color, used: false });
                }
            }
        }
    }
}

/// The tables the ruled lines make, with their cells empty. The lines they are made of are marked as used.
fn grids(page: &mut Page) -> Vec<(Rect, Grid)> {
    const NEAR: f32 = 2.5;
    let n = page.lines.len();
    if n < 4 || n > 6000 {
        return Vec::new();
    }
    let mut group: Vec<usize> = (0..n).collect();
    fn root(g: &mut [usize], mut i: usize) -> usize {
        while g[i] != i {
            g[i] = g[g[i]];
            i = g[i];
        }
        i
    }
    let touch = |a: &Line, b: &Line| {
        if a.lies != b.lies {
            b.at >= a.from - NEAR && b.at <= a.to + NEAR && a.at >= b.from - NEAR && a.at <= b.to + NEAR
        } else {
            (a.at - b.at).abs() <= 1.0 && a.from <= b.to + NEAR && b.from <= a.to + NEAR
        }
    };
    for i in 0..n {
        for j in i + 1..n {
            if touch(&page.lines[i], &page.lines[j]) {
                let (a, b) = (root(&mut group, i), root(&mut group, j));
                group[a] = b;
            }
        }
    }
    let mut sets: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..n {
        let r = root(&mut group, i);
        sets.entry(r).or_default().push(i);
    }
    let places = |mut v: Vec<f32>| {
        v.sort_by(f32::total_cmp);
        let mut out: Vec<f32> = Vec::new();
        for x in v {
            if out.last().is_none_or(|l| x - l > 3.0) {
                out.push(x);
            }
        }
        out
    };
    let mut out = Vec::new();
    let mut sets: Vec<Vec<usize>> = sets.into_values().collect();
    sets.sort_by_key(|s| s[0]);
    for set in sets {
        let of = |lies: bool| set.iter().map(|&i| page.lines[i]).filter(|l| l.lies == lies).collect::<Vec<_>>();
        let (hs, vs) = (of(true), of(false));
        let (ys, mut xs) = (places(hs.iter().map(|l| l.at).collect()), places(vs.iter().map(|l| l.at).collect()));
        // a table with no line down its sides goes as far as its lines across do
        if let (Some(&a), Some(&b)) = (xs.first(), xs.last()) {
            let (lo, hi) = hs.iter().fold((f32::MAX, f32::MIN), |(l, h), x| (l.min(x.from), h.max(x.to)));
            let most = |end: &dyn Fn(&Line) -> bool| ys.iter().filter(|y| hs.iter().any(|l| (l.at - **y).abs() <= 3.0 && end(l))).count() * 3 >= ys.len() * 2;
            if a - lo > 8.0 && most(&|l| l.from - lo < 3.0) {
                xs.insert(0, lo);
            }
            if hi - b > 8.0 && most(&|l| hi - l.to < 3.0) {
                xs.push(hi);
            }
        }
        if ys.len() < 2 || xs.len() < 2 || ys.len() > 400 || xs.len() > 60 {
            continue;
        }
        let r = Rect { x0: xs[0], y0: ys[0], x1: xs[xs.len() - 1], y1: ys[ys.len() - 1] };
        // (one box around the whole page is its frame, not a table)
        if xs.len() == 2 && ys.len() == 2 && r.h() > page.h * 0.6 {
            continue;
        }
        let covered = |ls: &[Line], a: f32, from: f32, to: f32| {
            let mid = (from + to) / 2.0;
            ls.iter().filter(|l| (l.at - a).abs() <= 3.0 && l.from <= mid && l.to >= mid).max_by(|a, b| a.width.total_cmp(&b.width)).map(|l| (l.color, l.width))
        };
        let (rows, cols) = (ys.len() - 1, xs.len() - 1);
        let v_at = |c: usize, r: usize| covered(&vs, xs[c], ys[r], ys[r + 1]);
        let h_at = |r: usize, c: usize| covered(&hs, ys[r], xs[c], xs[c + 1]);
        let mut taken = vec![false; rows * cols];
        let mut cells = Vec::new();
        for r in 0..rows {
            for c in 0..cols {
                if taken[r * cols + c] {
                    continue;
                }
                let mut w = 1;
                while c + w < cols && !taken[r * cols + c + w] && v_at(c + w, r).is_none() {
                    w += 1;
                }
                let mut h = 1;
                while r + h < rows && (c..c + w).all(|k| h_at(r + h, k).is_none()) && (c + 1..c + w).all(|k| v_at(k, r + h).is_none()) && (c..c + w).all(|k| !taken[(r + h) * cols + k]) {
                    h += 1;
                }
                for y in r..r + h {
                    for x in c..c + w {
                        taken[y * cols + x] = true;
                    }
                }
                let lines = [h_at(r, c), v_at(c, r), h_at(r + h, c), v_at(c + w, r)];
                cells.push(Cell { row: r, col: c, rows: h, cols: w, fill: None, lines, items: Vec::new() });
            }
        }
        for i in set {
            page.lines[i].used = true;
        }
        out.push((r, Grid { xs, ys, cells }));
    }
    out
}

/// What was painted under a place before `seq`: the last fill that covers it, white and none being the same.
fn under(fills: &[Fill], p: (f32, f32), seq: usize) -> Option<[u8; 3]> {
    fills.iter().filter(|f| f.seq < seq && f.r.has(p)).max_by_key(|f| f.seq).map(|f| f.color).filter(|c| c.iter().any(|v| *v < 250))
}

/// The places on a row where a column of prose ends and the next one begins. A gutter can be as narrow as a wide space (12 points beside
/// 10 point text): it is known by the lines above and under it, which all leave the same strip free with long lines on both sides.
fn gutters(page: &Page, rows: &[(f32, f32, Vec<usize>)]) -> Vec<Vec<f32>> {
    // each row as the stretches it covers, spaces between words closed
    let covered: Vec<Vec<(f32, f32)>> = rows
        .iter()
        .map(|(_, size, v)| {
            let mut s: Vec<(f32, f32)> = v.iter().map(|i| &page.letters[*i]).filter(|l| !l.text.trim().is_empty()).map(|l| (l.x, l.x + l.w)).collect();
            s.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut out: Vec<(f32, f32)> = Vec::new();
            for (a, b) in s {
                match out.last_mut() {
                    Some(o) if a - o.1 < size * 0.7 => o.1 = o.1.max(b),
                    _ => out.push((a, b)),
                }
            }
            out
        })
        .collect();
    let parted = |x: f32, around: &mut dyn Iterator<Item = usize>| {
        let (mut free, mut crossed) = (0, 0);
        let (mut left, mut right) = (Vec::new(), Vec::new());
        for k in around {
            if covered[k].iter().any(|(a, b)| *a < x - 1.0 && *b > x + 1.0) {
                crossed += 1;
                continue;
            }
            free += 1;
            left.extend(covered[k].iter().rfind(|(_, b)| *b <= x + 1.0).map(|(a, b)| b - a));
            right.extend(covered[k].iter().find(|(a, _)| *a >= x - 1.0).map(|(a, b)| b - a));
        }
        // (pieces of a formula beside it say nothing)
        let long = |v: &mut Vec<f32>, size: f32| {
            v.retain(|w| *w > size);
            v.len() >= 3 && v.len() * 5 >= free
        };
        free >= 6 && crossed * 5 <= free && long(&mut left, page.w * 0.2) && long(&mut right, page.w * 0.2)
    };
    (0..rows.len())
        .map(|k| {
            let (y, size, _) = &rows[k];
            let reach = size * 14.0;
            covered[k]
                .windows(2)
                .filter_map(|w| {
                    let near = |from: f32, to: f32| (0..rows.len()).filter(move |j| *j != k && rows[*j].0 >= y + from && rows[*j].0 <= y + to);
                    // (the strip may be a hair narrower on other lines: looked for near its right end, where the next column begins)
                    [w[1].0 - 3.0, (w[0].1 + w[1].0) / 2.0].into_iter().find(|x| parted(*x, &mut near(-reach, 0.0)) || parted(*x, &mut near(0.0, reach)) || parted(*x, &mut near(-reach / 2.0, reach / 2.0)))
                })
                .collect()
        })
        .collect()
}

/// Moves small letters that stand a little above or under a line, right beside a letter of it, into that line: x², H₂O.
fn raise(page: &Page, rows: &mut Vec<(f32, f32, Vec<usize>)>) {
    for k in 0..rows.len() {
        let mut v: Vec<usize> = rows[k].2.iter().copied().filter(|i| !page.letters[*i].text.trim().is_empty()).collect();
        v.sort_by(|a, b| page.letters[*a].x.total_cmp(&page.letters[*b].x));
        let mut from = 0;
        while from < v.len() {
            let mut to = from + 1;
            while to < v.len() && page.letters[v[to]].x - page.letters[v[to - 1]].x - page.letters[v[to - 1]].w < page.letters[v[to]].size * 0.5 {
                to += 1;
            }
            let run = &v[from..to];
            from = to;
            let (a, b) = (&page.letters[run[0]], &page.letters[run[run.len() - 1]]);
            let size = run.iter().map(|i| page.letters[*i].size).fold(0.0, f32::max);
            let home = (k.saturating_sub(6)..(k + 7).min(rows.len())).filter(|o| *o != k).find(|o| {
                rows[*o].2.iter().map(|i| &page.letters[*i]).any(|l| {
                    let beside = (a.x - l.x - l.w).abs() < l.size * 0.3 || (l.x - b.x - b.w).abs() < l.size * 0.3;
                    beside && size < l.size * 0.92 && (l.y - a.y).abs() < l.size * 0.6 && !l.text.trim().is_empty()
                })
            });
            if let Some(o) = home {
                rows[k].2.retain(|i| !run.contains(i));
                rows[o].2.extend(run);
            }
        }
    }
    rows.retain(|r| r.2.iter().any(|i| !page.letters[*i].text.trim().is_empty()));
}

fn segments(page: &Page, fonts: &[Font], standing: &[Line], boxes: &[Rect]) -> Vec<Seg> {
    let mut order: Vec<usize> = (0..page.letters.len()).collect();
    order.sort_by(|a, b| page.letters[*a].y.total_cmp(&page.letters[*b].y));
    let mut rows: Vec<(f32, f32, Vec<usize>)> = Vec::new();
    for i in order {
        let l = &page.letters[i];
        // (the last few rows only: they come from the top down)
        let fit = rows.iter_mut().rev().take(4).find(|(y, size, _)| {
            (l.y - *y).abs() < size.min(l.size) * 0.3
        });
        match fit {
            Some((y, size, v)) => {
                if l.size > *size {
                    (*y, *size) = (l.y, l.size);
                }
                v.push(i);
            }
            None => rows.push((l.y, l.size, vec![i])),
        }
    }
    raise(page, &mut rows);
    let mut out = Vec::new();
    let parted = gutters(page, &rows);
    for ((_, _, mut row), parted) in rows.into_iter().zip(parted) {
        row.sort_by(|a, b| page.letters[*a].x.total_cmp(&page.letters[*b].x));
        // the same letter painted twice (a poor man's bold) is one letter
        let mut kept: Vec<usize> = Vec::new();
        let mut twice = HashSet::new();
        for i in row {
            let l = &page.letters[i];
            let same = kept.iter().rev().take(3).find(|k| {
                let o = &page.letters[**k];
                o.text == l.text && (o.x - l.x).abs() < l.size * 0.08 && l.text != " " && (o.y - l.y).abs() < l.size * 0.08
            });
            match same {
                Some(k) => drop(twice.insert(*k)),
                None => kept.push(i),
            }
        }
        let mut piece: Vec<usize> = Vec::new();
        let mut end = 0.0f32;
        let mut pieces = Vec::new();
        for i in kept {
            let l = &page.letters[i];
            if l.text.trim().is_empty() && piece.is_empty() {
                continue;
            }
            if let Some(&last) = piece.last() {
                let o = &page.letters[last];
                let size = l.size.max(o.size);
                let split = |v: &Line| v.at > o.x + o.w * 0.5 && v.at < l.x + l.w * 0.5 && l.y > v.from - 1.0 && l.y - l.size * 0.3 < v.to + 1.0;
                let apart = boxes.iter().any(|b| b.has((o.x + o.w * 0.5, o.y - o.size * 0.3)) != b.has((l.x + l.w * 0.5, l.y - l.size * 0.3)));
                if l.x - end > size * 1.2 || parted.iter().any(|x| end <= *x + 1.0 && l.x >= *x - 1.0) || apart || standing.iter().any(split) {
                    pieces.push(std::mem::take(&mut piece));
                    if l.text.trim().is_empty() {
                        continue;
                    }
                }
            }
            if !l.text.trim().is_empty() {
                end = l.x + l.w;
            }
            piece.push(i);
        }
        pieces.push(piece);
        for piece in pieces {
            let solid: Vec<&Letter> = piece.iter().map(|i| &page.letters[*i]).filter(|l| !l.text.trim().is_empty()).collect();
            let Some(big) = solid.iter().max_by(|a, b| a.size.total_cmp(&b.size)) else { continue };
            let (size, y, seq) = (big.size, big.y, big.seq);
            let r = Rect { x0: solid[0].x, y0: y - size * 0.8, x1: solid.iter().map(|l| l.x + l.w).fold(0.0, f32::max), y1: y + size * 0.22 };
            let mut runs: Vec<(String, Look)> = Vec::new();
            let mut end: Option<f32> = None;
            // (between letters that follow each other, never over a space)
            let mut gaps: Vec<f32> = piece
                .windows(2)
                .map(|w| (&page.letters[w[0]], &page.letters[w[1]]))
                .filter(|(a, b)| !a.text.trim().is_empty() && !b.text.trim().is_empty())
                .map(|(a, b)| b.x - a.x - a.w)
                .collect();
            gaps.sort_by(f32::total_cmp);
            let apart = if gaps.len() > 3 { gaps[gaps.len() / 4] } else { 0.0 };
            // (letters drawn together are a narrower line: written at their natural width the text would need more lines)
            let middle = if gaps.len() > 5 { gaps[gaps.len() / 2] } else { 0.0 };
            let apart = if apart > size * 0.08 { apart } else if middle < -0.01 * size && middle > -0.2 * size { middle } else { 0.0 };
            let mut between: Vec<f32> = solid.windows(2).map(|w| w[1].x - w[0].x - w[0].w).filter(|g| *g > size * 0.17).collect();
            between.sort_by(f32::total_cmp);
            let usual = between.get(between.len() / 3).copied().unwrap_or(0.0);
            for &i in &piece {
                let l = &page.letters[i];
                let f = &fonts[l.font / 2];
                let raised = if l.size < size * 0.92 && l.y < y - size * 0.12 {
                    1
                } else if l.size < size * 0.92 && l.y > y + size * 0.06 {
                    -1
                } else {
                    0
                };
                let look = Look { font: f.name.clone(), bold: f.bold || l.font % 2 == 1 || twice.contains(&i), italic: f.italic, size: if raised == 0 { l.size } else { size }, color: l.color, under: false, raised, spread: (apart * 20.0).round() as i32 };
                let text: String = l.text.chars().map(plain_char).filter(|c| !c.is_control()).collect();
                let blank = text.trim().is_empty();
                // a gap with no space in it is a space nobody wrote
                let room = end.map_or(0.0, |e| l.x - e - apart);
                let gap = room > l.size.min(size) * 0.17 && !blank;
                let ends_blank = runs.last().is_none_or(|r| r.0.ends_with(' '));
                let mut add = String::new();
                if gap && !ends_blank {
                    add.push(' ');
                }
                // much wider than the other gaps of the line: more than one space (not a line stretched to the column's width)
                if gap && room > size * 0.7 && room > usual * 1.8 {
                    for _ in 1..((room / (size * 0.27)).round() as usize).min(5) {
                        add.push('\u{A0}');
                    }
                }
                if !(blank && ends_blank) {
                    add.push_str(if blank { " " } else { &text });
                }
                match runs.last_mut() {
                    Some((t, k)) if *k == look || blank => t.push_str(&add),
                    _ => {
                        // (the space stands with the run before)
                        if let (Some(s), Some((t, _))) = (add.strip_prefix(' '), runs.last_mut()) {
                            t.push(' ');
                            add = s.to_string();
                        }
                        runs.push((add, look));
                    }
                }
                if !blank {
                    end = Some(l.x + l.w);
                }
            }
            while let Some((t, _)) = runs.last_mut() {
                let cut = t.trim_end().len();
                t.truncate(cut);
                if t.is_empty() {
                    runs.pop();
                } else {
                    break;
                }
            }
            if !runs.is_empty() {
                out.push(Seg { fill: under(&page.fills, r.mid(), seq), r, y, size, runs });
            }
        }
    }
    out
}

/// Signs from a private corner of the fonts (the bullets of Symbol and Wingdings) as the ones everybody has; a joined "ﬁ" stays two letters.
fn plain_char(c: char) -> char {
    match c {
        '\u{F0B7}' | '\u{F06C}' | '\u{F09F}' => '•',
        '\u{F0A7}' | '\u{F06E}' => '▪',
        '\u{F0D8}' => '➢',
        '\u{F0FC}' => '✓',
        '\u{F076}' => '❖',
        '\u{A0}' => ' ',
        c => c,
    }
}

/// Whether the text begins as an item of a list does; how many letters the mark has.
fn marked(t: &str) -> Option<usize> {
    let first = t.chars().next()?;
    let word = t.split(' ').next().unwrap_or(t);
    if "•▪◦●○■□➢✓❖‣⁃·–—-*".contains(first) && word.chars().count() == 1 {
        return Some(1);
    }
    if let Some(n) = word.strip_prefix('[').and_then(|w| w.strip_suffix(']')) {
        return (!n.is_empty() && n.len() <= 3 && n.chars().all(|c| c.is_ascii_digit())).then(|| word.chars().count());
    }
    let body = word.strip_suffix(['.', ')'])?;
    let body = body.strip_prefix('(').unwrap_or(body);
    let numbered = !body.is_empty() && body.len() <= 6 && body.split('.').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()));
    let lettered = body.chars().count() == 1 && body.chars().all(char::is_alphabetic);
    (numbered || lettered).then(|| word.chars().count())
}

// ---------------------------------------------------------------------------------------------------------------------------------
// the Word side
// ---------------------------------------------------------------------------------------------------------------------------------

#[derive(Default)]
struct Out {
    media: Vec<(String, Vec<u8>)>,
    next: u32,
    /// The sizes of letters that are headings, the largest first.
    heads: Vec<i32>,
    words: HashSet<String>,
}

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            c if (c as u32) < 32 || matches!(c, '\u{FFFE}' | '\u{FFFF}') => {}
            c => o.push(c),
        }
    }
    o
}

fn hex(c: [u8; 3]) -> String {
    format!("{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

fn tw(pt: f32) -> i32 {
    (pt * 20.0).round() as i32
}

/// One line of a paragraph: pieces with a wide gap between them stand apart by tabs.
type Row = Vec<Seg>;

fn row_rect(r: &Row) -> Rect {
    r.iter().skip(1).fold(r[0].r, |a, s| a.with(&s.r))
}

impl Out {
    fn runs(&self, runs: &[(String, Look)], out: &mut String) {
        for (t, l) in runs {
            if t.is_empty() {
                continue;
            }
            let f = esc(&l.font);
            let _ = write!(out, "<w:r><w:rPr><w:rFonts w:ascii=\"{f}\" w:hAnsi=\"{f}\" w:eastAsia=\"{f}\" w:cs=\"{f}\"/>");
            if l.bold {
                out.push_str("<w:b/>");
            }
            if l.italic {
                out.push_str("<w:i/>");
            }
            if l.color != [0; 3] {
                let _ = write!(out, "<w:color w:val=\"{}\"/>", hex(l.color));
            }
            if l.spread != 0 {
                let _ = write!(out, "<w:spacing w:val=\"{}\"/>", l.spread);
            }
            let _ = write!(out, "<w:sz w:val=\"{}\"/>", ((l.size * 2.0).round() as i32).max(2));
            if l.under {
                out.push_str("<w:u w:val=\"single\"/>");
            }
            match l.raised {
                1 => out.push_str("<w:vertAlign w:val=\"superscript\"/>"),
                -1 => out.push_str("<w:vertAlign w:val=\"subscript\"/>"),
                _ => {}
            }
            out.push_str("</w:rPr>");
            for (i, part) in t.split('\t').enumerate() {
                if i > 0 {
                    out.push_str("<w:tab/>");
                }
                if !part.is_empty() {
                    let _ = write!(out, "<w:t xml:space=\"preserve\">{}</w:t>", esc(part));
                }
            }
            out.push_str("</w:r>");
        }
    }

    /// Writes the lines of one paragraph. `room` is what it stands in, `y` how far down the text before it reaches.
    fn para(&self, rows: &[Row], room: Rect, y: &mut f32, out: &mut String) {
        let n = rows.len();
        let size = rows.iter().flatten().map(|s| s.size).fold(0.0, f32::max);
        let ys: Vec<f32> = rows.iter().map(|r| r[0].y).collect();
        let pitch = if n > 1 { (ys[n - 1] - ys[0]) / (n - 1) as f32 } else { (size * 1.2).min(((ys[0] - *y) / 0.8).max(size)) };
        let rects: Vec<Rect> = rows.iter().map(row_rect).collect();
        let before = (ys[0] - pitch * 0.8 - *y).max(0.0);
        *y = ys[n - 1] + pitch * 0.2;
        let r = rects.iter().skip(1).fold(rects[0], |a, b| a.with(b));
        let (left, right) = (r.x0 - room.x0, room.x1 - r.x1);
        let tabs = rows.iter().any(|r| r.len() > 1);
        let same = |f: &dyn Fn(&Rect) -> f32, v: &[Rect]| v.iter().all(|x| (f(x) - f(&v[0])).abs() < 2.0);
        let mark = marked(&rows[0][0].text());
        let align = if tabs || mark.is_some() {
            "left"
        } else if n == 1 {
            if left > 8.0 && (left - right).abs() < 4.0 {
                "center"
            } else if right < 2.0 && left > room.w() * 0.35 {
                "right"
            } else {
                "left"
            }
        } else if !same(&|x| x.x0, &rects) && same(&|x| x.mid().0, &rects) {
            "center"
        } else if same(&|x| x.x1, &rects) && !same(&|x| x.x0, &rects[1..]) {
            "right"
        } else if n > 2 && same(&|x| x.x1, &rects[..n - 1]) || n == 2 && (rects[0].x1 - room.x1).abs() < 1.5 {
            "both"
        } else {
            "left"
        };
        out.push_str("<w:p><w:pPr>");
        let fill = rows[0][0].fill;
        if let Some(c) = fill.filter(|_| rows.iter().flatten().all(|s| s.fill == fill)) {
            let _ = write!(out, "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{}\"/>", hex(c));
        }
        // the first line and the ones under it
        let (first, rest) = (rects[0].x0 - room.x0, rects[1..].iter().map(|r| r.x0 - room.x0).fold(f32::MAX, f32::min));
        let mut stops = String::new();
        let mut base = if n > 1 { rest } else { first };
        if tabs {
            for s in rows.iter().flat_map(|r| r.iter().skip(1)) {
                let _ = write!(stops, "<w:tab w:val=\"left\" w:pos=\"{}\"/>", tw(s.r.x0 - room.x0));
            }
            if mark.is_some() && rows[0].len() == 2 {
                base = rows[0][1].r.x0 - room.x0;
            }
        }
        if !stops.is_empty() {
            let _ = write!(out, "<w:tabs>{stops}</w:tabs>");
        }
        let _ = write!(out, "<w:spacing w:before=\"{}\" w:after=\"0\" w:line=\"{}\" w:lineRule=\"exact\"/>", tw(before), tw(pitch).max(20));
        match align {
            "center" | "right" => {}
            _ => {
                // (a line alone gets room to spare: a font this PC lacks may be a little wider)
                let r = if n == 1 { -(rects[0].w() * 0.15).max(12.0) } else { (right - 2.0).min(room.w() * 0.6) };
                let _ = write!(out, "<w:ind w:left=\"{}\" w:right=\"{}\"", tw(base), tw(r));
                let d = tw(first - base);
                match d {
                    0 => {}
                    d if d > 0 => drop(write!(out, " w:firstLine=\"{d}\"")),
                    d => drop(write!(out, " w:hanging=\"{}\"", -d)),
                }
                out.push_str("/>");
            }
        }
        if align != "left" {
            let _ = write!(out, "<w:jc w:val=\"{align}\"/>");
        }
        if let Some(l) = self.heads.iter().position(|h| *h == (size * 2.0).round() as i32).filter(|_| n <= 3 && !tabs) {
            let _ = write!(out, "<w:outlineLvl w:val=\"{}\"/>", l.min(8));
        }
        out.push_str("</w:pPr>");
        // (a hair tighter: a line the PDF has squeezed must not need one line more; stretched to the width, nobody sees it)
        let tight = i32::from(align == "both");
        let mut all: Vec<(String, Look)> = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            if i > 0 {
                self.join(&mut all, &row[0].text());
            }
            for (k, s) in row.iter().enumerate() {
                if k > 0 && let Some((t, _)) = all.last_mut() {
                    t.push('\t');
                }
                for (t, l) in &s.runs {
                    match all.last_mut() {
                        Some((o, m)) if m == l => o.push_str(t),
                        _ => all.push((t.clone(), l.clone())),
                    }
                }
            }
        }
        all.iter_mut().for_each(|r| r.1.spread -= tight);
        self.runs(&all, out);
        out.push_str("</w:p>");
    }

    /// A line at the foot of the page, held in its place there: text that grows above it cannot push it to the next page.
    fn foot(&self, s: &Seg, page: f32, out: &mut String) {
        let wide = s.r.w() * 1.15 + 12.0;
        let middle = (s.r.mid().0 - page / 2.0).abs() < 4.0;
        let x = if middle { s.r.mid().0 - wide / 2.0 } else { s.r.x0 };
        let pitch = s.size * 1.2;
        let _ = write!(
            out,
            "<w:p><w:pPr><w:framePr w:w=\"{}\" w:wrap=\"around\" w:vAnchor=\"page\" w:hAnchor=\"page\" w:x=\"{}\" w:y=\"{}\"/><w:spacing w:before=\"0\" w:after=\"0\" w:line=\"{}\" w:lineRule=\"exact\"/><w:jc w:val=\"{}\"/></w:pPr>",
            tw(wide),
            tw(x).max(1),
            tw(s.y - pitch * 0.8).max(1),
            tw(pitch),
            if middle { "center" } else { "left" }
        );
        self.runs(&s.runs, out);
        out.push_str("</w:p>");
    }

    /// The end of a line inside a paragraph is a space, or nothing where a word was cut in two for the line's sake.
    fn join(&self, all: &mut [(String, Look)], next: &str) {
        let Some((t, _)) = all.last_mut() else { return };
        if t.ends_with('\u{AD}') {
            t.pop();
            return;
        }
        if let Some(head) = t.strip_suffix('-') {
            let a: String = head.chars().rev().take_while(|c| c.is_alphabetic()).collect::<Vec<_>>().into_iter().rev().collect();
            let b: String = next.chars().take_while(|c| c.is_alphabetic()).collect();
            let word = |s: &str| self.words.contains(&s.to_lowercase());
            if a.chars().count() >= 2 && b.chars().next().is_some_and(char::is_lowercase) && !word(&format!("{a}-{b}")) && (word(&format!("{a}{b}")) || !(word(&a) && word(&b))) {
                t.pop();
            }
            return;
        }
        if !t.ends_with(' ') {
            t.push(' ');
        }
    }

    fn picture(&mut self, r: Rect, p: &Pic, room: Rect, y: &mut f32, out: &mut String) {
        self.next += 1;
        let id = self.next;
        self.media.push((format!("image{id}.{}", p.ext), p.data.clone()));
        let emu = |pt: f32| (pt.max(0.5) * 12_700.0) as i64;
        let (w, h) = (emu(r.w()), emu(r.h()));
        let graphic = format!(
            "<a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:pic><pic:nvPicPr><pic:cNvPr id=\"{id}\" name=\"image{id}\"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed=\"rId{}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{w}\" cy=\"{h}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic>",
            id + 10
        );
        if p.behind {
            let _ = write!(
                out,
                "<w:p><w:pPr><w:spacing w:before=\"0\" w:after=\"0\" w:line=\"20\" w:lineRule=\"exact\"/></w:pPr><w:r><w:drawing><wp:anchor distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\" simplePos=\"0\" relativeHeight=\"{id}\" behindDoc=\"1\" locked=\"0\" layoutInCell=\"0\" allowOverlap=\"1\"><wp:simplePos x=\"0\" y=\"0\"/><wp:positionH relativeFrom=\"page\"><wp:posOffset>{}</wp:posOffset></wp:positionH><wp:positionV relativeFrom=\"page\"><wp:posOffset>{}</wp:posOffset></wp:positionV><wp:extent cx=\"{w}\" cy=\"{h}\"/><wp:wrapNone/><wp:docPr id=\"{id}\" name=\"Picture {id}\"/><wp:cNvGraphicFramePr/>{graphic}</wp:anchor></w:drawing></w:r></w:p>",
                (r.x0.max(0.0) * 12_700.0) as i64,
                (r.y0.max(0.0) * 12_700.0) as i64
            );
            *y += 1.0;
            return;
        }
        let before = (r.y0 - *y).max(0.0);
        *y = r.y1.max(*y);
        let _ = write!(
            out,
            "<w:p><w:pPr><w:spacing w:before=\"{}\" w:after=\"0\" w:line=\"240\" w:lineRule=\"auto\"/><w:ind w:left=\"{}\" w:right=\"-200\"/></w:pPr><w:r><w:rPr><w:sz w:val=\"2\"/></w:rPr><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{w}\" cy=\"{h}\"/><wp:docPr id=\"{id}\" name=\"Picture {id}\"/><wp:cNvGraphicFramePr/>{graphic}</wp:inline></w:drawing></w:r></w:p>",
            tw(before),
            tw(r.x0 - room.x0)
        );
    }

    /// A line of nothing: Word wants one between two tables and at the end of a cell.
    fn thin(&self, before: f32, extra: &str, out: &mut String) {
        let _ = write!(out, "<w:p><w:pPr><w:spacing w:before=\"{}\" w:after=\"0\" w:line=\"20\" w:lineRule=\"exact\"/>{extra}<w:rPr><w:sz w:val=\"2\"/></w:rPr></w:pPr></w:p>", tw(before.max(0.0)));
    }

    /// The beginning of a table whose columns end at `xs`, `y` moved to its top.
    fn open(&self, xs: &[f32], top: f32, room: Rect, y: &mut f32, after_table: bool, out: &mut String) {
        if after_table || top - *y > 1.5 {
            self.thin(top - *y - 1.0, "", out);
        }
        *y = top.max(*y);
        let _ = write!(
            out,
            "<w:tbl><w:tblPr><w:tblW w:w=\"{}\" w:type=\"dxa\"/><w:tblInd w:w=\"{}\" w:type=\"dxa\"/><w:tblLayout w:type=\"fixed\"/><w:tblCellMar><w:left w:w=\"0\" w:type=\"dxa\"/><w:right w:w=\"0\" w:type=\"dxa\"/></w:tblCellMar></w:tblPr><w:tblGrid>",
            tw(xs[xs.len() - 1] - xs[0]),
            tw(xs[0] - room.x0)
        );
        for w in xs.windows(2) {
            let _ = write!(out, "<w:gridCol w:w=\"{}\"/>", tw(w[1] - w[0]).max(1));
        }
        out.push_str("</w:tblGrid>");
    }

    fn grid(&mut self, mut g: Grid, room: Rect, y: &mut f32, after_table: bool, out: &mut String) {
        self.open(&g.xs, g.ys[0], room, y, after_table, out);
        let border = |line: Option<([u8; 3], f32)>, side: &str| match line {
            Some((c, w)) => format!("<w:{side} w:val=\"single\" w:sz=\"{}\" w:space=\"0\" w:color=\"{}\"/>", ((w * 8.0).round() as i32).clamp(2, 48), hex(c)),
            None => format!("<w:{side} w:val=\"nil\"/>"),
        };
        let (rows, cols) = (g.ys.len() - 1, g.xs.len() - 1);
        let mut owner = vec![usize::MAX; rows * cols];
        for (i, c) in g.cells.iter().enumerate() {
            for r in c.row..c.row + c.rows {
                for k in c.col..c.col + c.cols {
                    owner[r * cols + k] = i;
                }
            }
        }
        for r in 0..rows {
            let _ = write!(out, "<w:tr><w:trPr><w:cantSplit/><w:trHeight w:val=\"{}\" w:hRule=\"atLeast\"/></w:trPr>", tw(g.ys[r + 1] - g.ys[r]).max(1));
            let mut c = 0;
            while c < cols {
                let i = owner[r * cols + c];
                let (row, span, down, fill, l) = {
                    let k = &g.cells[i];
                    (k.row, k.cols, k.rows, k.fill, k.lines)
                };
                let area = Rect { x0: g.xs[c], y0: g.ys[row], x1: g.xs[c + span], y1: g.ys[row + down] };
                let _ = write!(out, "<w:tc><w:tcPr><w:tcW w:w=\"{}\" w:type=\"dxa\"/>", tw(area.w()));
                if span > 1 {
                    let _ = write!(out, "<w:gridSpan w:val=\"{span}\"/>");
                }
                if down > 1 {
                    out.push_str(if r == row { "<w:vMerge w:val=\"restart\"/>" } else { "<w:vMerge/>" });
                }
                let _ = write!(out, "<w:tcBorders>{}{}{}{}</w:tcBorders>", border(l[0], "top"), border(l[1], "left"), border(l[2], "bottom"), border(l[3], "right"));
                if let Some(f) = fill {
                    let _ = write!(out, "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{}\"/>", hex(f));
                }
                out.push_str("</w:tcPr>");
                let items = if r == row { std::mem::take(&mut g.cells[i].items) } else { Vec::new() };
                self.cell(items, area, out);
                out.push_str("</w:tc>");
                c += span;
            }
            out.push_str("</w:tr>");
        }
        out.push_str("</w:tbl>");
        *y = g.ys[rows];
    }

    fn cell(&mut self, items: Vec<Item>, area: Rect, out: &mut String) {
        let mut y = area.y0;
        let ends_open = matches!(items.iter().max_by(|a, b| a.r.y1.total_cmp(&b.r.y1)).map(|i| &i.what), Some(What::Text(_) | What::Picture(_)));
        let from = out.len();
        self.flow(items, area, &mut y, out);
        if !ends_open || !out[from..].ends_with("</w:p>") {
            self.thin(0.0, "", out);
        }
    }

    /// Lays `items` down from the top of `room`: columns side by side, everything else one under the other.
    fn flow(&mut self, mut items: Vec<Item>, room: Rect, y: &mut f32, out: &mut String) {
        items.sort_by(|a, b| a.r.y0.total_cmp(&b.r.y0).then(a.r.x0.total_cmp(&b.r.x0)));
        // what lies behind the text first
        let (behind, items): (Vec<Item>, Vec<Item>) = items.into_iter().partition(|i| matches!(&i.what, What::Picture(p) if p.behind));
        for i in behind {
            if let What::Picture(p) = &i.what {
                self.picture(i.r, p, room, y, out);
            }
        }
        // the bands: things whose heights overlap stand side by side
        let mut bands: Vec<(Rect, Vec<Item>)> = Vec::new();
        for i in items {
            match bands.last_mut() {
                Some((r, v)) if i.r.y0 < r.y1 - (r.h().min(i.r.h()) * 0.4).min(6.0) => {
                    *r = r.with(&i.r);
                    v.push(i);
                }
                _ => bands.push((i.r, vec![i])),
            }
        }
        let mut lines: Vec<Row> = Vec::new();
        let mut after_table = false;
        let mut k = 0;
        let mut bands: Vec<Option<(Rect, Vec<Item>)>> = bands.into_iter().map(Some).collect();
        while k < bands.len() {
            let several = bands[k].as_ref().is_some_and(|b| b.1.len() > 1);
            let (n, cuts) = if several { side_by_side(&bands[k..]) } else { (0, Vec::new()) };
            if n > 0 {
                self.paras(std::mem::take(&mut lines), room, y, &mut after_table, out);
                let taken: Vec<(Rect, Vec<Item>)> = bands[k..k + n].iter_mut().filter_map(Option::take).collect();
                self.columns(taken, &cuts, room, y, after_table, out);
                after_table = true;
                k += n;
                continue;
            }
            let (_, mut v) = bands[k].take().unwrap_or((room, Vec::new()));
            k += 1;
            if v.iter().all(|i| matches!(i.what, What::Text(_))) {
                v.sort_by(|a, b| a.r.x0.total_cmp(&b.r.x0));
                lines.push(v.into_iter().filter_map(|i| if let What::Text(s) = i.what { Some(s) } else { None }).collect());
                continue;
            }
            self.paras(std::mem::take(&mut lines), room, y, &mut after_table, out);
            for i in v {
                match i.what {
                    What::Text(s) => self.paras(vec![vec![s]], room, y, &mut after_table, out),
                    What::Picture(p) => {
                        self.picture(i.r, &p, room, y, out);
                        after_table = false;
                    }
                    What::Rule(c, w) => {
                        let extra = format!("<w:ind w:left=\"{}\" w:right=\"{}\"/>", tw(i.r.x0 - room.x0), tw(room.x1 - i.r.x1));
                        let line = format!("<w:pBdr><w:top w:val=\"single\" w:sz=\"{}\" w:space=\"0\" w:color=\"{}\"/></w:pBdr>", ((w * 8.0).round() as i32).clamp(2, 48), hex(c));
                        let _ = write!(out, "<w:p><w:pPr>{line}<w:spacing w:before=\"{}\" w:after=\"0\" w:line=\"20\" w:lineRule=\"exact\"/>{extra}</w:pPr></w:p>", tw((i.r.y0 - *y).max(0.0)));
                        *y = (*y).max(i.r.y0) + 1.0;
                        after_table = false;
                    }
                    What::Table(g) => {
                        self.grid(g, room, y, after_table, out);
                        after_table = true;
                    }
                }
            }
        }
        self.paras(lines, room, y, &mut after_table, out);
    }

    fn paras(&mut self, rows: Vec<Row>, room: Rect, y: &mut f32, after_table: &mut bool, out: &mut String) {
        if rows.is_empty() {
            return;
        }
        *after_table = false;
        let right = rows.iter().map(|r| row_rect(r).x1).fold(0.0, f32::max);
        let widest = rows.iter().map(|r| row_rect(r).w()).fold(0.0, f32::max);
        let mut para: Vec<Row> = Vec::new();
        for row in rows {
            if let Some(prev) = para.last() {
                let (p, r) = (row_rect(prev), row_rect(&row));
                let (a, b) = (&prev[0], &row[0]);
                let gap = b.y - a.y;
                let pitch = if para.len() > 1 { (a.y - para[0][0].y) / (para.len() - 1) as f32 } else { a.size.max(b.size) * 1.5 };
                let start = para[0][0].r.x0;
                let mark = marked(&para[0][0].text());
                let hang = para[0].get(1).filter(|_| mark.is_some()).map(|s| s.r.x0);
                let placed = if para.len() > 1 {
                    (r.x0 - p.x0).abs() < 2.5
                } else {
                    r.x0 <= start + 2.5 && start - r.x0 < 60.0 || mark.is_some() && hang.map_or(r.x0 - start < 40.0 && r.x0 > start, |h| (r.x0 - h).abs() < 4.0)
                };
                let bold = |s: &Seg| s.runs.iter().all(|r| r.1.bold);
                let on = gap > 0.0
                    && gap < pitch * 1.18
                    && (a.size - b.size).abs() < a.size * 0.08
                    && row.len() == 1
                    && (prev.len() == 1 || hang.is_some() && para.len() == 1)
                    && marked(&b.text()).is_none()
                    && placed
                    && a.fill == b.fill
                    && bold(a) == bold(b)
                    // (short lines one under the other in the middle are lines of their own: names, addresses)
                    && !((p.mid().0 - r.mid().0).abs() < 2.0 && (p.x0 - r.x0).abs() > 3.0 && p.w() < widest * 0.8)
                    // (the next word would have found room on the line before: that line was the paragraph's last)
                    && p.x1 + b.first_word() + a.size * 0.25 > right - 1.5;
                if !on {
                    self.para(&std::mem::take(&mut para), room, y, out);
                }
            }
            para.push(row);
        }
        self.para(&para, room, y, out);
    }

    /// Bands that stand side by side in the columns `cuts` part them into: rows of a table without lines when they read as one, else one
    /// row whose cells hold a column each.
    fn columns(&mut self, bands: Vec<(Rect, Vec<Item>)>, cuts: &[f32], room: Rect, y: &mut f32, after_table: bool, out: &mut String) {
        let all = bands.iter().skip(1).fold(bands[0].0, |a, b| a.with(&b.0));
        let cols = cuts.len() + 1;
        let col = |r: &Rect| cuts.iter().filter(|c| r.x0 > **c - 1.0).count();
        let texts = |b: &(Rect, Vec<Item>)| b.1.iter().filter(|i| matches!(i.what, What::Text(_))).count();
        // prose fills its column, line after line; a table's cells do not
        let mut full = vec![(0usize, 0usize); cols];
        let mut widest = vec![0.0f32; cols];
        for i in bands.iter().flat_map(|b| &b.1) {
            widest[col(&i.r)] = widest[col(&i.r)].max(i.r.w());
        }
        for i in bands.iter().flat_map(|b| &b.1) {
            let c = col(&i.r);
            full[c].1 += 1;
            full[c].0 += usize::from(i.r.w() > widest[c] * 0.8);
        }
        let prose = bands.len() > 4 && full.iter().filter(|(f, n)| *n > 3 && f * 10 >= n * 6).count() >= 2;
        let plain = bands.iter().all(|b| b.1.iter().all(|i| matches!(i.what, What::Text(_) | What::Rule(..))));
        let rowwise = bands.iter().filter(|b| texts(b) > 0).all(|b| {
            let mut seen = HashSet::new();
            b.1.iter().all(|i| matches!(i.what, What::Rule(..)) || seen.insert(col(&i.r)))
        });
        let filled = bands.iter().filter(|b| texts(b) > 1).count() * 10 >= bands.iter().filter(|b| texts(b) > 0).count() * 6;
        let table = plain && rowwise && filled && !prose;
        let ruled = table && bands.iter().flat_map(|b| &b.1).any(|i| matches!(i.what, What::Rule(..)));
        // (lines across end where they end; columns of text have a little more room than they need, a cell cuts off what stands out of it)
        let mut xs = vec![if ruled { all.x0 } else { room.x0.min(all.x0) }];
        xs.extend(cuts);
        xs.push(if ruled { all.x1 } else { room.x1.max(all.x1) + 5.0 });
        self.open(&xs, all.y0, room, y, after_table, out);
        if table {
            let mut rule: Option<([u8; 3], f32)> = None;
            let n = bands.len();
            let tops: Vec<f32> = bands.iter().map(|b| b.0.y0).collect();
            for (k, (r, items)) in bands.into_iter().enumerate() {
                if let [Item { what: What::Rule(c, w), .. }] = items.as_slice() {
                    rule = Some((*c, *w));
                    continue;
                }
                let bottom = if k + 1 < n { tops[k + 1] } else { r.y1 };
                let _ = write!(out, "<w:tr><w:trPr><w:cantSplit/><w:trHeight w:val=\"{}\" w:hRule=\"atLeast\"/></w:trPr>", tw(bottom - r.y0).max(1));
                let mut cells: Vec<Vec<Item>> = (0..cols).map(|_| Vec::new()).collect();
                for i in items {
                    if matches!(i.what, What::Text(_)) {
                        cells[col(&i.r)].push(i);
                    }
                }
                for (c, v) in cells.into_iter().enumerate() {
                    let _ = write!(out, "<w:tc><w:tcPr><w:tcW w:w=\"{}\" w:type=\"dxa\"/>", tw(xs[c + 1] - xs[c]));
                    if let Some((c, w)) = rule {
                        let _ = write!(out, "<w:tcBorders><w:top w:val=\"single\" w:sz=\"{}\" w:space=\"0\" w:color=\"{}\"/></w:tcBorders>", ((w * 8.0).round() as i32).clamp(2, 48), hex(c));
                    }
                    out.push_str("</w:tcPr>");
                    self.cell(v, Rect { x0: xs[c], y0: r.y0, x1: xs[c + 1], y1: bottom }, out);
                    out.push_str("</w:tc>");
                }
                rule = None;
                out.push_str("</w:tr>");
            }
            if let Some((c, w)) = rule {
                out.push_str("<w:tr><w:trPr><w:cantSplit/><w:trHeight w:val=\"20\" w:hRule=\"exact\"/></w:trPr>");
                for k in 0..cols {
                    let _ = write!(out, "<w:tc><w:tcPr><w:tcW w:w=\"{}\" w:type=\"dxa\"/><w:tcBorders><w:top w:val=\"single\" w:sz=\"{}\" w:space=\"0\" w:color=\"{}\"/></w:tcBorders></w:tcPr>", tw(xs[k + 1] - xs[k]), ((w * 8.0).round() as i32).clamp(2, 48), hex(c));
                    self.thin(0.0, "", out);
                    out.push_str("</w:tc>");
                }
                out.push_str("</w:tr>");
            }
        } else {
            out.push_str("<w:tr>");
            let mut cells: Vec<Vec<Item>> = (0..cols).map(|_| Vec::new()).collect();
            for i in bands.into_iter().flat_map(|b| b.1) {
                cells[col(&i.r)].push(i);
            }
            for (c, v) in cells.into_iter().enumerate() {
                // (a column ends where its own text ends, so that its paragraphs know a full line from a short one)
                let end = v.iter().map(|i| i.r.x1).fold(xs[c], f32::max).min(xs[c + 1]);
                let _ = write!(out, "<w:tc><w:tcPr><w:tcW w:w=\"{}\" w:type=\"dxa\"/>", tw(xs[c + 1] - xs[c]));
                if end > xs[c] {
                    let _ = write!(out, "<w:tcMar><w:right w:w=\"{}\" w:type=\"dxa\"/></w:tcMar>", tw(xs[c + 1] - end));
                }
                out.push_str("</w:tcPr>");
                let area = Rect { x0: xs[c], y0: all.y0, x1: end, y1: all.y1 };
                self.cell(v, area, out);
                out.push_str("</w:tc>");
            }
            out.push_str("</w:tr>");
        }
        out.push_str("</w:tbl>");
        *y = all.y1;
    }
}

/// How many of the bands, from the first on, stand in the same columns, and where these are parted. Nothing for a single line: a gap in
/// it is a tab.
fn side_by_side(bands: &[Option<(Rect, Vec<Item>)>]) -> (usize, Vec<f32>) {
    let free = |upto: usize| -> Vec<(f32, f32)> {
        let mut spans: Vec<(f32, f32)> = bands[..upto].iter().flatten().filter(|b| !(b.1.len() == 1 && matches!(b.1[0].what, What::Rule(..)))).flat_map(|b| b.1.iter().map(|i| (i.r.x0, i.r.x1))).collect();
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut gaps = Vec::new();
        let mut end = f32::MIN;
        for (a, b) in spans {
            if end > f32::MIN && a - end >= 7.0 {
                gaps.push((end, a));
            }
            end = end.max(b);
        }
        // (the numbers of a list are not a column: each belongs to the line beside it)
        let mut from = f32::MIN;
        gaps.retain(|(a, b)| {
            let mut held = bands[..upto].iter().flatten().flat_map(|x| &x.1).filter(|i| i.r.x0 >= from && i.r.x1 <= *a).peekable();
            let marks = held.peek().is_some() && held.all(|i| matches!(&i.what, What::Text(s) if marked(&s.text()) == Some(s.text().chars().count())));
            if !marks {
                from = *b - 0.5;
            }
            !marks
        });
        gaps
    };
    let mut best = (0, Vec::new());
    let mut first = 0;
    for n in 1..=bands.len() {
        let gaps = free(n);
        if gaps.is_empty() {
            break;
        }
        if n == 1 {
            first = gaps.len();
        }
        // (a table of three columns does not go on into prose of two)
        if gaps.len() * 2 < first {
            break;
        }
        best = (n, gaps);
    }
    let (mut n, mut gaps) = best;
    // the last bands with one piece only are the text after it, not a part of it, unless they stand in a column of their own
    while n > 1 {
        let Some(b) = &bands[n - 1] else { break };
        let left = gaps.first().map_or(0.0, |g| g.0);
        if b.1.len() == 1 && b.1[0].r.x0 < left && b.1[0].r.x1 <= left + 1.0 && bands[..n - 1].iter().flatten().filter(|b| b.1.len() > 1).count() < n / 2 {
            n -= 1;
        } else {
            break;
        }
    }
    let both = bands[..n].iter().flatten().filter(|b| b.1.len() > 1).count();
    let big = bands[..n].iter().flatten().flat_map(|b| &b.1).any(|i| !matches!(i.what, What::Text(_) | What::Rule(..)));
    if n == 0 || both < 2 && !big {
        return (0, Vec::new());
    }
    gaps = free(n);
    (n, gaps.iter().map(|g| (g.0 * 0.35 + g.1 * 0.65).min(g.1 - 1.0)).collect())
}

/// A JPEG of the file as it is, when Word shows it as the page does.
fn own_jpeg(pdf: &Pdf, id: ObjectId) -> Option<Vec<u8>> {
    let s = pdf.get_object(id).ok()?.as_stream().ok()?;
    let filter = get(pdf, &s.dict, b"Filter")?;
    let dct = match filter {
        Object::Name(n) => n == b"DCTDecode",
        Object::Array(a) => a.len() == 1 && a[0].as_name().is_ok_and(|n| n == b"DCTDecode"),
        _ => false,
    };
    if !dct || s.dict.has(b"SMask") || s.dict.has(b"Mask") || s.dict.has(b"Decode") || !s.content.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let reader = image::ImageReader::with_format(std::io::Cursor::new(&s.content), image::ImageFormat::Jpeg);
    let color = image::ImageDecoder::color_type(&reader.into_decoder().ok()?);
    // (one of four inks is turned over in many programs)
    let channels = get(pdf, &s.dict, b"ColorSpace").and_then(|o| o.as_name().ok()).is_some_and(|n| n == b"DeviceCMYK");
    (!channels && matches!(color, image::ColorType::Rgb8 | image::ColorType::L8)).then(|| s.content.clone())
}

fn read_page<'a>(reader: &mut Reader<'a>, id: ObjectId) -> anyhow::Result<Page> {
    let pdf = reader.pdf;
    // the paper: its size and turning may stand with the pages above it
    let mut boxed: Option<Vec<f32>> = None;
    let mut turn: Option<i64> = None;
    let mut res: Vec<&Dictionary> = Vec::new();
    let mut node = pdf.get_dictionary(id).ok();
    for _ in 0..64 {
        let Some(d) = node else { break };
        for key in [b"CropBox".as_slice(), b"MediaBox"] {
            if boxed.is_none() {
                boxed = get(pdf, d, key).and_then(|o| o.as_array().ok()).filter(|a| a.len() == 4).map(|a| a.iter().map(|o| pdf.dereference(o).map(|(_, o)| num(o)).unwrap_or(0.0)).collect());
            }
        }
        turn = turn.or_else(|| get(pdf, d, b"Rotate").and_then(|o| o.as_i64().ok()));
        if let Some(r) = dict(pdf, d, b"Resources") {
            res.push(r);
        }
        node = dict(pdf, d, b"Parent");
    }
    let b = boxed.filter(|b| (b[2] - b[0]).abs() > 1.0 && (b[3] - b[1]).abs() > 1.0).unwrap_or_else(|| vec![0.0, 0.0, 595.0, 842.0]);
    let (x0, y0, x1, y1) = (b[0].min(b[2]), b[1].min(b[3]), b[0].max(b[2]), b[1].max(b[3]));
    let (w, h) = (x1 - x0, y1 - y0);
    let (base, w, h) = match turn.unwrap_or(0).rem_euclid(360) {
        90 => ([0.0, 1.0, 1.0, 0.0, -y0, -x0], h, w),
        180 => ([-1.0, 0.0, 0.0, 1.0, x1, -y0], w, h),
        270 => ([0.0, -1.0, -1.0, 0.0, y1, x1], h, w),
        _ => ([1.0, 0.0, 0.0, -1.0, -x0, y1], w, h),
    };
    let mut page = Page { w, h, ..Page::default() };
    let content = pdf.get_page_content(id);
    let st = State { ctm: base, fill: [0; 3], stroke: [0; 3], ink: (false, false), line: 1.0, font: None, size: 1.0, tc: 0.0, tw: 0.0, tz: 1.0, tl: 0.0, ts: 0.0, tr: 0 };
    reader.run(&mut page, &content, res, st, 0);
    Ok(page)
}

/// The things of a page, ready to be laid down.
fn items(page: &mut Page, no: u32, reader: &Reader, draw: Option<&Drawer>, lost: &mut usize) -> (Vec<Item>, bool) {
    let paper = Rect { x0: 0.0, y0: 0.0, x1: page.w, y1: page.h };
    let draw_at = |r: Rect, wide: f32| draw.and_then(|d| d(no, [r.x0, r.y0, r.x1, r.y1], wide.clamp(60.0, 3000.0) as u32));
    // drawings: curves that touch are one
    let mut drawn: Vec<Drawn> = Vec::new();
    for d in std::mem::take(&mut page.drawn) {
        let mut d = d;
        let mut k = 0;
        while k < drawn.len() {
            if drawn[k].r.near(&d.r, 4.0) {
                let o = drawn.swap_remove(k);
                d = Drawn { r: d.r.with(&o.r), color: if o.r.w() * o.r.h() > d.r.w() * d.r.h() { o.color } else { d.color }, seq: d.seq.min(o.seq), n: d.n + o.n };
                k = 0;
            } else {
                k += 1;
            }
        }
        drawn.push(d);
    }
    // words drawn as shapes, with letters behind them for the search only: taken apart they would be a heap of small pictures
    let words = drawn.iter().filter(|d| d.n > 1 && d.r.h() < 60.0).map(|d| page.letters.iter().filter(|l| d.r.has((l.x + l.w / 2.0, l.y - l.size * 0.3))).count()).filter(|n| *n > 0);
    let (shapes, in_them) = words.fold((0, 0), |a, n| (a.0 + 1, a.1 + n));
    if shapes > 5 && in_them * 2 > page.letters.len() && let Some(data) = draw_at(paper, page.w * 2.6) {
        return (vec![Item { r: paper, what: What::Picture(Pic { data, ext: "png", behind: true }) }], true);
    }
    let mut out = Vec::new();
    let mut covered: Vec<Rect> = Vec::new();
    drawn.sort_by_key(|d| d.seq);
    for d in drawn {
        let r = Rect { x0: d.r.x0.max(0.0), y0: d.r.y0.max(0.0), x1: d.r.x1.min(page.w), y1: d.r.y1.min(page.h) };
        let inside = page.letters.iter().filter(|l| r.has((l.x + l.w / 2.0, l.y - l.size * 0.3))).count();
        // a rounded box with text in it, or the page's ground, is a colour under the text
        if d.n <= 3 && inside > 0 || inside > 500 || r.w() * r.h() > paper.w() * paper.h() * 0.8 {
            if let Some(color) = d.color {
                page.fills.push(Fill { r, color, seq: d.seq });
            }
            continue;
        }
        if r.w() < 3.0 && r.h() < 3.0 {
            continue;
        }
        // (a hair around it: a line is as wide as its pen)
        let r = Rect { x0: (r.x0 - 1.0).max(0.0), y0: (r.y0 - 1.0).max(0.0), x1: (r.x1 + 1.0).min(page.w), y1: (r.y1 + 1.0).min(page.h) };
        match draw_at(r, r.w() * 3.5) {
            Some(data) => {
                covered.push(r);
                out.push(Item { r, what: What::Picture(Pic { data, ext: "png", behind: false }) });
            }
            None => *lost += 1,
        }
    }
    // a formula in several storeys (sums, roots, tall brackets) stays as it is drawn: letters in a line would make nonsense of it
    let tall = |l: &Letter| l.text.contains('\u{FFFD}') || { let n = reader.fonts[l.font / 2].name.to_lowercase(); n.contains("cmex") || n.contains("mathext") };
    let bounds = |l: &Letter| if tall(l) { Rect { x0: l.x, y0: l.y - l.size * 0.3, x1: l.x + l.w, y1: l.y + l.size * 0.9 } } else { Rect { x0: l.x, y0: l.y - l.size * 0.75, x1: l.x + l.w, y1: l.y + l.size * 0.22 } };
    for k in 0..page.letters.len() {
        let l = &page.letters[k];
        if !tall(l) || covered.iter().any(|r| r.has(bounds(l).mid())) {
            continue;
        }
        let (mut r, size) = (bounds(l), l.size);
        let mut inside = vec![false; page.letters.len()];
        loop {
            let mut grown = false;
            for (i, o) in page.letters.iter().enumerate() {
                let b = bounds(o);
                if !inside[i] && !o.text.trim().is_empty() && b.x0 < r.x1 + size && b.x1 > r.x0 - size && b.y0 < r.y1 + 1.0 && b.y1 > r.y0 - 1.0 {
                    inside[i] = true;
                    r = r.with(&b);
                    grown = true;
                }
            }
            if !grown || r.h() > 100.0 {
                break;
            }
        }
        if r.h() > 100.0 || r.h() < size * 1.8 || inside.iter().filter(|i| **i).count() > 160 {
            continue;
        }
        let r = Rect { x0: (r.x0 - 1.0).max(0.0), y0: (r.y0 - 1.0).max(0.0), x1: (r.x1 + 1.0).min(page.w), y1: (r.y1 + 1.0).min(page.h) };
        if let Some(data) = draw_at(r, r.w() * 4.0) {
            covered.push(r);
            out.push(Item { r, what: What::Picture(Pic { data, ext: "png", behind: false }) });
        }
    }
    // the letters and lines that are in such a picture already
    page.letters.retain(|l| !covered.iter().any(|r| r.has((l.x + l.w / 2.0, l.y - l.size * 0.3))));
    page.lines.retain(|l| {
        let mid = (l.from + l.to) / 2.0;
        !covered.iter().any(|r| r.has(if l.lies { (mid, l.at) } else { (l.at, mid) }))
    });
    for s in std::mem::take(&mut page.shown) {
        if covered.iter().any(|r| r.has(s.r.mid())) {
            continue;
        }
        let over = page.letters.iter().filter(|l| l.seq > s.seq && s.r.has((l.x + l.w / 2.0, l.y - l.size * 0.3))).count();
        let own = s.id.filter(|_| s.upright).and_then(|id| own_jpeg(reader.pdf, id));
        // (drawn from the page, the letters on it would be there twice)
        let pic = match own {
            Some(data) => Some((data, "jpg")),
            None => {
                let native = s.id.and_then(|id| reader.pdf.get_object(id).ok()).and_then(|o| o.as_stream().ok()).and_then(|o| get(reader.pdf, &o.dict, b"Width")).map(num).unwrap_or(0.0);
                draw_at(s.r, native.max(s.r.w() * 2.0)).map(|d| (d, "png"))
            }
        };
        match pic {
            Some((data, ext)) => {
                let behind = over > 0 && ext == "jpg";
                if ext == "png" && over > 0 {
                    page.letters.retain(|l| !s.r.has((l.x + l.w / 2.0, l.y - l.size * 0.3)));
                }
                out.push(Item { r: s.r, what: What::Picture(Pic { data, ext, behind }) });
            }
            None => *lost += 1,
        }
    }
    let mut tables = grids(page);
    let standing: Vec<Line> = page.lines.iter().filter(|l| l.used && !l.lies).copied().collect();
    let boxes: Vec<Rect> = tables.iter().map(|t| t.0).collect();
    let mut segs = segments(page, &reader.fonts, &standing, &boxes);
    // a line right under words underlines them; the others part the page
    for l in page.lines.iter().filter(|l| l.lies && !l.used) {
        let hit: Vec<usize> = (0..segs.len()).filter(|&i| {
            let s = &segs[i];
            l.at > s.y - s.size * 0.02 && l.at < s.y + s.size * 0.28 && l.from < s.r.x1 - 1.0 && l.to > s.r.x0 + 1.0 && l.width < s.size * 0.2
        }).collect();
        if !hit.is_empty() && l.from > segs[hit[0]].r.x0 - 4.0 && l.to < segs[hit[hit.len() - 1]].r.x1 + 4.0 {
            for i in hit {
                underline(&mut segs[i], l.from, l.to);
            }
        } else if l.to - l.from > 8.0 {
            out.push(Item { r: Rect { x0: l.from, y0: l.at - 0.5, x1: l.to, y1: l.at + 0.5 }, what: What::Rule(l.color, l.width) });
        }
    }
    out.extend(segs.into_iter().map(|s| Item { r: s.r, what: What::Text(s) }));
    // into the tables they are in, the innermost one first
    tables.sort_by(|a, b| (a.0.w() * a.0.h()).total_cmp(&(b.0.w() * b.0.h())));
    for k in 0..tables.len() {
        let (r, mut g) = (tables[k].0, std::mem::replace(&mut tables[k].1, Grid { xs: vec![], ys: vec![], cells: vec![] }));
        for c in &mut g.cells {
            let area = Rect { x0: g.xs[c.col], y0: g.ys[c.row], x1: g.xs[c.col + c.cols], y1: g.ys[c.row + c.rows] };
            c.fill = page.fills.iter().filter(|f| f.r.has(area.mid()) && f.r.w() > area.w() * 0.7 && f.r.h() > area.h() * 0.7).max_by_key(|f| f.seq).map(|f| f.color).filter(|c| c.iter().any(|v| *v < 250));
            let (inside, rest): (Vec<Item>, Vec<Item>) = std::mem::take(&mut out).into_iter().partition(|i| area.has(i.r.mid()) && i.r.h() <= area.h() + 6.0 && !matches!(&i.what, What::Picture(p) if p.behind));
            out = rest;
            c.items = inside;
            for i in &mut c.items {
                if let What::Text(s) = &mut i.what {
                    s.fill = s.fill.filter(|f| Some(*f) != c.fill);
                }
            }
        }
        out.push(Item { r, what: What::Table(g) });
    }
    (out, false)
}

/// Marks the letters of `s` between `from` and `to` as underlined.
fn underline(s: &mut Seg, from: f32, to: f32) {
    let all = s.text().chars().count().max(1) as f32;
    let place = |i: usize| s.r.x0 + s.r.w() * i as f32 / all;
    if from <= s.r.x0 + s.size * 0.5 && to >= s.r.x1 - s.size * 0.5 {
        s.runs.iter_mut().for_each(|r| r.1.under = true);
        return;
    }
    // whole words only: where a letter stands is a guess here
    let mut out: Vec<(String, Look)> = Vec::new();
    let mut i = 0;
    for (t, l) in &s.runs {
        for word in t.split_inclusive(' ') {
            let n = word.chars().count();
            let mid = (place(i) + place(i + n)) / 2.0;
            let look = Look { under: l.under || mid > from && mid < to, ..l.clone() };
            i += n;
            match out.last_mut() {
                Some((o, k)) if *k == look => o.push_str(word),
                _ => out.push((word.to_string(), look)),
            }
        }
    }
    s.runs = out;
}

fn walk<'a>(items: &'a [Item], f: &mut dyn FnMut(&'a Seg)) {
    for i in items {
        match &i.what {
            What::Text(s) => f(s),
            What::Table(g) => g.cells.iter().for_each(|c| walk(&c.items, f)),
            _ => {}
        }
    }
}

/// `bytes` of a PDF as the bytes of a DOCX, and what could not be kept. `progress` is told the pages done and all of them; `false` stops it.
pub fn pdf_to_docx(bytes: &[u8], title: &str, draw: Option<&Drawer>, progress: &dyn Fn(u32, u32) -> bool) -> anyhow::Result<Option<(Vec<u8>, Vec<String>)>> {
    let mut pdf = Pdf::load_mem(bytes).context("the PDF could not be read")?;
    if pdf.is_encrypted() {
        pdf.decrypt("").map_err(|_| anyhow::anyhow!("the PDF is locked with a password"))?;
    }
    let ids: Vec<ObjectId> = pdf.get_pages().into_values().collect();
    anyhow::ensure!(!ids.is_empty(), "the PDF has no pages");
    let mut reader = Reader { pdf: &pdf, fonts: Vec::new(), by_id: HashMap::new() };
    let mut pages: Vec<(f32, f32, Vec<Item>)> = Vec::new();
    let (mut scans, mut turned, mut lost, mut odd, mut letters) = (0, 0, 0, 0usize, 0usize);
    let total = ids.len() as u32;
    for (n, id) in ids.into_iter().enumerate() {
        if !progress(n as u32, total) {
            return Ok(None);
        }
        let mut page = read_page(&mut reader, id)?;
        let whole = Rect { x0: 0.0, y0: 0.0, x1: page.w, y1: page.h };
        let unknown = page.letters.iter().filter(|l| l.text.contains('\u{FFFD}')).count();
        let seen = page.letters.iter().filter(|l| !l.text.trim().is_empty()).count();
        // a scan, a map, or letters nobody can name: the page stays a picture
        let picture = page.ops > MAX_OPS || seen == 0 && (page.hidden > 0 || !page.shown.is_empty() || !page.drawn.is_empty()) || unknown * 3 > seen;
        if picture && let Some(data) = draw.and_then(|d| d(n as u32, [0.0, 0.0, page.w, page.h], (page.w * 2.6) as u32)) {
            scans += 1;
            pages.push((page.w, page.h, vec![Item { r: whole, what: What::Picture(Pic { data, ext: "png", behind: true }) }]));
            continue;
        }
        turned += usize::from(page.turned > 0);
        odd += unknown;
        letters += seen;
        let (found, whole) = items(&mut page, n as u32, &reader, draw, &mut lost);
        scans += usize::from(whole);
        pages.push((page.w, page.h, found));
    }
    let mut out = Out::default();
    // the usual size of the text, and the larger ones that are headings
    let mut sizes: HashMap<i32, usize> = HashMap::new();
    for (_, _, items) in &pages {
        walk(items, &mut |s| {
            let t = s.text();
            *sizes.entry((s.size * 2.0).round() as i32).or_default() += t.chars().count();
            for w in t.split(|c: char| !c.is_alphanumeric() && c != '-').filter(|w| !w.ends_with('-') && !w.is_empty()) {
                out.words.insert(w.to_lowercase());
            }
        });
    }
    let usual = sizes.iter().max_by_key(|(_, n)| **n).map_or(22, |(s, _)| *s);
    out.heads = sizes.keys().copied().filter(|s| *s as f32 >= usual as f32 * 1.18).collect();
    out.heads.sort_by_key(|s| -s);
    out.heads.truncate(4);
    let mut body = String::new();
    let last = pages.len() - 1;
    for (n, (w, h, mut items)) in pages.into_iter().enumerate() {
        for _ in 0..3 {
            let Some(k) = (0..items.len()).filter(|k| !matches!(&items[*k].what, What::Picture(p) if p.behind)).max_by(|a, b| items[*a].r.y1.total_cmp(&items[*b].r.y1)) else { break };
            let top = items[k].r.y0;
            let alone = items.iter().enumerate().all(|(i, o)| i == k || o.r.y1 < top - 4.0 || matches!(&o.what, What::Picture(p) if p.behind));
            if !alone || top < h * 0.88 || items.len() < 2 || !matches!(items[k].what, What::Text(_)) {
                break;
            }
            // (the last line of the text itself is no foot)
            let above = items.iter().enumerate().filter(|(i, _)| *i != k).map(|(_, o)| o.r.y1).fold(0.0, f32::max);
            if top - above < items[k].r.h() * 0.9 {
                break;
            }
            if let What::Text(s) = items.remove(k).what {
                out.foot(&s, w, &mut body);
            }
        }
        let front: Vec<Rect> = items.iter().filter(|i| !matches!(&i.what, What::Picture(p) if p.behind)).map(|i| i.r).collect();
        let r = front.iter().skip(1).fold(front.first().copied().unwrap_or(Rect { x0: 56.0, y0: 56.0, x1: w - 56.0, y1: h - 56.0 }), |a, b| a.with(b));
        let room = Rect { x0: r.x0.clamp(0.0, w * 0.4), y0: (r.y0 - 3.0).clamp(0.0, h * 0.9), x1: r.x1.clamp(w * 0.6, w), y1: h };
        let mut y = room.y0;
        out.flow(items, room, &mut y, &mut body);
        // (room is left at the foot: a font this PC lacks may take a little more)
        let foot = ((h - r.y1) * 0.2).clamp(0.0, 20.0);
        let turn = if w > h { " w:orient=\"landscape\"" } else { "" };
        let sect = format!(
            "<w:sectPr><w:type w:val=\"nextPage\"/><w:pgSz w:w=\"{}\" w:h=\"{}\"{turn}/><w:pgMar w:top=\"{}\" w:right=\"{}\" w:bottom=\"{}\" w:left=\"{}\" w:header=\"0\" w:footer=\"0\" w:gutter=\"0\"/></w:sectPr>",
            tw(w),
            tw(h),
            tw(room.y0),
            tw(w - room.x1),
            tw(foot),
            tw(room.x0)
        );
        if n < last {
            let _ = write!(body, "<w:p><w:pPr><w:spacing w:before=\"0\" w:after=\"0\" w:line=\"20\" w:lineRule=\"exact\"/>{sect}</w:pPr></w:p>");
        } else {
            if body.ends_with("</w:tbl>") || body.is_empty() {
                out.thin(0.0, "", &mut body);
            }
            body.push_str(&sect);
        }
    }
    progress(total, total);
    let mut notes = Vec::new();
    if scans > 0 {
        notes.push(format!("{scans} page(s) are a picture: their text cannot be changed"));
    }
    if turned > 0 {
        notes.push(format!("text written sideways was left out on {turned} page(s)"));
    }
    if lost > 0 {
        notes.push(format!("{lost} drawing(s) were left out"));
    }
    if odd > 0 && letters > 0 {
        notes.push(format!("{odd} letter(s) have no name in the PDF"));
    }
    Ok(Some((packed(&body, &out.media, title)?, notes)))
}

fn packed(body: &str, media: &[(String, Vec<u8>)], title: &str) -> anyhow::Result<Vec<u8>> {
    use std::io::Write as _;
    const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
    let document = format!(
        "{HEAD}<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><w:body>{body}</w:body></w:document>"
    );
    let mut rels = format!("{HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/>");
    for (i, (name, _)) in media.iter().enumerate() {
        let _ = write!(rels, "<Relationship Id=\"rId{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"media/{name}\"/>", i + 11);
    }
    rels.push_str("</Relationships>");
    let styles = format!("{HEAD}<w:styles xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"Calibri\" w:hAnsi=\"Calibri\" w:eastAsia=\"Calibri\" w:cs=\"Calibri\"/><w:sz w:val=\"22\"/></w:rPr></w:rPrDefault><w:pPrDefault/></w:docDefaults><w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/><w:qFormat/></w:style></w:styles>");
    let core = format!("{HEAD}<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:title>{}</dc:title><dc:creator>MoonFiles</dc:creator></cp:coreProperties>", esc(title));
    let types = format!("{HEAD}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Default Extension=\"png\" ContentType=\"image/png\"/><Default Extension=\"jpg\" ContentType=\"image/jpeg\"/><Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/><Override PartName=\"/word/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml\"/><Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/></Types>");
    let root = format!("{HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/></Relationships>");
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let with = |m| zip::write::SimpleFileOptions::default().compression_method(m);
    for (name, text) in [("[Content_Types].xml", types), ("_rels/.rels", root), ("word/document.xml", document), ("word/_rels/document.xml.rels", rels), ("word/styles.xml", styles), ("docProps/core.xml", core)] {
        zip.start_file(name, with(zip::CompressionMethod::Deflated))?;
        zip.write_all(text.as_bytes())?;
    }
    for (name, data) in media {
        zip.start_file(format!("word/media/{name}"), with(zip::CompressionMethod::Stored))?;
        zip.write_all(data)?;
    }
    Ok(zip.finish()?.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fonts_own_table_is_read() {
        let t = to_unicode(b"/CMapName /X def 1 begincodespacerange <00> <FF> endcodespacerange 2 beginbfchar <41> <0130> <42><00660069> endbfchar 2 beginbfrange <43> <45> <0061> <50> <51> [<0041> <005A>] endbfrange");
        let t: Vec<(u32, &str)> = t.iter().map(|(c, s)| (*c, s.as_str())).collect();
        assert_eq!(t, [(0x41, "İ"), (0x42, "fi"), (0x43, "a"), (0x44, "b"), (0x45, "c"), (0x50, "A"), (0x51, "Z")]);
    }

    #[test]
    fn font_names_say_what_they_are() {
        assert_eq!(font_name("ABCDEF+NimbusRomNo9L-MediItal"), ("Times New Roman".into(), true, true));
        assert_eq!(font_name("NimbusMonL-Regu"), ("Courier New".into(), false, false));
        assert_eq!(font_name("ABCDEF+OpenSans-Bold"), ("Open Sans".into(), true, false));
        assert_eq!(font_name("ArialMT"), ("Arial".into(), false, false));
        assert!(!font_name("Roboto-Medium").1);
    }

    /// A page of A4 with this content and one font, Courier (every letter 0.6 of its size wide).
    fn page(content: &str) -> Vec<u8> {
        use lopdf::{Stream, dictionary};
        let mut d = Pdf::with_version("1.5");
        let font = d.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Courier" });
        let body = d.add_object(Stream::new(dictionary! {}, content.as_bytes().to_vec()));
        let pages = d.new_object_id();
        let one = d.add_object(dictionary! { "Type" => "Page", "Parent" => pages, "Contents" => body, "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()], "Resources" => dictionary! { "Font" => dictionary! { "F" => font } } });
        d.objects.insert(pages, Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => vec![one.into()], "Count" => 1 }));
        let root = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        d.trailer.set("Root", root);
        let mut out = Vec::new();
        d.save_to(&mut out).unwrap();
        out
    }

    fn body(pdf: &[u8]) -> String {
        let (docx, _) = pdf_to_docx(pdf, "x", None, &|_, _| true).unwrap().unwrap();
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(docx)).unwrap();
        let mut s = String::new();
        std::io::Read::read_to_string(&mut z.by_name("word/document.xml").unwrap(), &mut s).unwrap();
        s
    }

    #[test]
    fn two_columns_are_not_read_across_though_some_lines_meet() {
        // 10 point lines 12 apart on the left and 11 apart on the right, with a gutter of 10 points: every now and then two stand level
        let mut c = String::from("BT /F 10 Tf ");
        for i in 0..40 {
            let _ = write!(c, "1 0 0 1 50 {} Tm (left {i:02} words on this line to its end) Tj ", 780 - i * 12);
            let _ = write!(c, "1 0 0 1 294 {} Tm (right {i:02} words of the other column go) Tj ", 780 - i * 11);
        }
        c.push_str("ET");
        let b = body(&page(&c));
        let text: String = b.split("<w:t").skip(1).filter_map(|t| t.split_once('>')?.1.split_once('<').map(|p| p.0)).collect::<Vec<_>>().join(" ");
        let (last_left, first_right) = (text.rfind("left").unwrap(), text.find("right").unwrap());
        assert!(last_left < first_right, "{text}");
        assert_eq!((text.matches("left").count(), text.matches("right").count()), (40, 40));
    }

    #[test]
    fn a_large_heading_does_not_take_in_the_lines_of_the_column_beside_it() {
        let b = body(&page("BT /F 16 Tf 1 0 0 1 50 700 Tm (Heading) Tj /F 10 Tf 1 0 0 1 294 706 Tm (first line of prose) Tj 1 0 0 1 294 694 Tm (other line of prose) Tj ET"));
        assert!(b.contains("first line of prose") && b.contains("other line of prose") && b.contains("Heading"), "{b}");
    }

    #[test]
    fn a_small_letter_under_the_line_is_lowered_and_stays_in_its_place() {
        let b = body(&page("BT /F 12 Tf 1 0 0 1 60 700 Tm (K/I) Tj /F 8 Tf 1 0 0 1 81.6 697.5 Tm (0) Tj /F 12 Tf 1 0 0 1 86.4 700 Tm (- 1) Tj ET"));
        assert!(b.contains("subscript"), "{b}");
        let (k, zero, one) = (b.find("K/I").unwrap(), b.find(">0<").unwrap(), b.find("- 1").unwrap());
        assert!(k < zero && zero < one);
        assert!(!b.contains("<w:tab/>"), "{b}");
    }

    /// What is read from a PDF named in `PDF_LOOK`, for a person to look at.
    #[test]
    #[ignore = "for a person"]
    fn look() {
        let Ok(path) = std::env::var("PDF_LOOK") else { return };
        let pdf = Pdf::load(&path).unwrap();
        let mut reader = Reader { pdf: &pdf, fonts: Vec::new(), by_id: HashMap::new() };
        for (n, id) in pdf.get_pages().into_values().take(3).enumerate() {
            let p = read_page(&mut reader, id).unwrap();
            println!("page {n}: {}x{} ops {} hidden {} turned {} shown {} drawn {} letters {}", p.w, p.h, p.ops, p.hidden, p.turned, p.shown.len(), p.drawn.len(), p.letters.len());
            for l in p.letters.iter().filter(|l| std::env::var("PDF_NEAR").map_or(l.seq < 90, |y| (l.y - y.parse::<f32>().unwrap()).abs() < 12.0)) {
                print!("[{} {:.1},{:.1} w{:.1} s{:.1} f{}]", l.text, l.x, l.y, l.w, l.size, l.font);
            }
            println!();
        }
        for f in &reader.fonts {
            println!("{} bold {} wide {} known {}", f.name, f.bold, f.wide, f.text.len());
        }
    }
}
