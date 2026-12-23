//! Text tools: TCASE, TCOUNT, TORIENT, SCALETEXT, JUSTIFYTEXT, TEXTALIGN, TEXTMASK, TCIRCLE,
//! ARCTEXT and TXTEXP.

use std::collections::HashSet;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

use cadcraft_doc::{EntityKind, HAlign, MTextBackground, RawTag, Text, VAlign, Wipeout};
use cadcraft_geom::{Bounds2, Mat3, PolyVertex, Vec2};
use serde_json::{Value, json};

use super::super::helpers::{circle, lwpoly};
use super::super::{CommandSpec, bad, bool_or, f64_or, size_param, str_param};
use super::{Ask, Q, SelectAsk, ask, bounds_of, corners, hexes, text_box, text_frame, texts, with_rotation};
use crate::{Result, Session};

const CASES: &[&str] = &["Sentence", "Lower", "Upper", "Title", "tOggle"];
const TCASE_ASK: &[Ask] = &[ask("case", "Select case", Q::Kw(CASES), "Upper")];
const TCOUNT_ASK: &[Ask] = &[
    ask("sort", "Sort selected objects by", Q::Kw(&["X", "Y", "Select"]), "Y"),
    ask("start", "Starting number", Q::Num, "1"),
    ask("step", "Increment", Q::Num, "1"),
    ask("mode", "Placement of numbers in text", Q::Kw(&["Overwrite", "Prefix", "Suffix", "Find"]), "Prefix"),
];
const TORIENT_ASK: &[Ask] = &[ask("angle", "New absolute rotation <Most readable>", Q::Num, "")];
const SCALETEXT_ASK: &[Ask] = &[ask("height", "Specify new height", Q::Num, "2.5")];
const JUSTIFY_KW: &[&str] = &["Left", "Center", "Right", "Middle", "TL", "TC", "TR", "ML", "MC", "MR", "BL", "BC", "BR"];
const JUSTIFY_ASK: &[Ask] = &[ask("justify", "Enter a justification option", Q::Kw(JUSTIFY_KW), "Left")];
const TEXTALIGN_ASK: &[Ask] = &[
    ask("align", "Alignment", Q::Kw(&["Left", "Center", "Right"]), "Left"),
    ask("spacing", "Line spacing <keep>", Q::Num, ""),
];
const TEXTMASK_ASK: &[Ask] = &[ask("offset", "Mask offset factor (times the text height)", Q::Num, "0.35")];
const TCIRCLE_ASK: &[Ask] = &[
    ask("offset", "Distance offset factor (times the text height)", Q::Num, "0.35"),
    ask("shape", "Enclose text with", Q::Kw(&["Circle", "Slot", "Rectangle"]), "Circle"),
    ask("size", "Create", Q::Kw(&["Variable", "Constant"]), "Variable"),
];

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("tcase", "Change Text Case", run_tcase)
            .menu(&["Express", "Text", "Change Text Case"])
            .params("{handles?, case?: sentence|lower|upper|title|toggle (default upper)}")
            .interactive(|_| SelectAsk::boxed("TCASE", run_tcase, true, TCASE_ASK)),
        CommandSpec::new("tcount", "Auto Number", run_tcount)
            .menu(&["Express", "Text", "Auto Number"])
            .params("{handles?, sort?: x|y|select (default y: top to bottom), start? (1), step? (1), mode?: overwrite|prefix|suffix|find (default prefix), find? (the text find replaces, default #), separator? (\" \")}")
            .interactive(|_| SelectAsk::boxed("TCOUNT", run_tcount, true, TCOUNT_ASK)),
        CommandSpec::new("torient", "Rotate Text", run_torient)
            .menu(&["Express", "Text", "Rotate Text"])
            .params("{handles?, angle? (degrees; default: turn each text the most readable way, left to right or bottom to top)}")
            .interactive(|_| SelectAsk::boxed("TORIENT", run_torient, true, TORIENT_ASK)),
        CommandSpec::new("scaletext", "Scale Text", run_scaletext)
            .menu(&["Modify", "Object", "Text", "Scale"])
            .params("{handles?, height? | factor?} (each text keeps its insertion point)")
            .interactive(|_| SelectAsk::boxed("SCALETEXT", run_scaletext, true, SCALETEXT_ASK)),
        CommandSpec::new("justifytext", "Justify Text", run_justifytext)
            .menu(&["Modify", "Object", "Text", "Justify"])
            .alias(&["tjust"])
            .params("{handles?, justify: left|center|right|middle|TL|TC|TR|ML|MC|MR|BL|BC|BR} (the text stays where it is)")
            .interactive(|_| SelectAsk::boxed("JUSTIFYTEXT", run_justifytext, true, JUSTIFY_ASK)),
        CommandSpec::new("textalign", "Text Align", run_textalign)
            .menu(&["Express", "Text", "Text Align"])
            .params("{handles (the first is the reference), align?: left|center|right, spacing? (baseline to baseline; default: rows stay)}")
            .interactive(|_| SelectAsk::boxed("TEXTALIGN", run_textalign, true, TEXTALIGN_ASK)),
        CommandSpec::new("textmask", "Text Mask", run_textmask)
            .menu(&["Express", "Text", "Text Mask"])
            .params("{handles?, offset? (times the text height, default 0.35), unmask?: false} (multiline text gets a background mask, text a wipeout behind it)")
            .interactive(|_| SelectAsk::boxed("TEXTMASK", run_textmask, true, TEXTMASK_ASK)),
        CommandSpec::new("textunmask", "Unmask Text", run_textunmask)
            .menu(&["Express", "Text", "Unmask Text"])
            .params("{handles?}")
            .interactive(|_| SelectAsk::boxed("TEXTUNMASK", run_textunmask, true, &[])),
        CommandSpec::new("tcircle", "Enclose Text with Object", run_tcircle)
            .menu(&["Express", "Text", "Enclose Text with Object"])
            .params("{handles?, shape?: circle|slot|rectangle, offset? (times the text height, default 0.35), size?: variable|constant}")
            .interactive(|_| SelectAsk::boxed("TCIRCLE", run_tcircle, true, TCIRCLE_ASK)),
        CommandSpec::new("arctext", "Arc-Aligned Text...", run_arctext)
            .menu(&["Express", "Text", "Arc-Aligned Text..."])
            .params("{handle (an arc or circle), text, height? (TEXTSIZE), offset? (from the arc, default 0), side?: outside|inside, align?: fit|left|right|center (default center), style?}"),
        CommandSpec::new("txtexp", "Explode Text", run_txtexp)
            .menu(&["Express", "Text", "Explode Text"])
            .params("{handles?} (text becomes polylines of its glyphs)")
            .interactive(|_| SelectAsk::boxed("TXTEXP", run_txtexp, true, &[])),
    ]
}

// ---------------- TCASE ----------------

#[derive(Clone, Copy, PartialEq)]
enum Case {
    Upper,
    Lower,
    Sentence,
    Title,
    Toggle,
}

/// The pieces of a text: visible characters (`true`) and formatting codes kept as they are.
fn pieces(s: &str) -> Vec<(String, bool)> {
    let cs: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(&c) = cs.get(i) {
        let next = cs.get(i + 1).copied();
        let take = |n: usize| cs.get(i..(i + n).min(cs.len())).unwrap_or(&[]).iter().collect::<String>();
        let n = match (c, next) {
            ('\\', Some(k)) if "fFHhWwQqTtAaCcpS".contains(k) => cs.get(i..).map_or(1, |r| r.iter().position(|x| *x == ';').map_or(r.len(), |p| p + 1)),
            ('\\', Some(_)) => 2,
            ('%', Some('%')) => {
                let digits = cs.get(i + 2..).map_or(0, |r| r.iter().take(3).take_while(|x| x.is_ascii_digit()).count());
                if digits == 3 { 5 } else { 3 }
            }
            ('<', Some('>')) => 2,
            ('{' | '}', _) => 1,
            _ => 0,
        };
        if n > 0 {
            out.push((take(n), false));
            i += n;
        } else {
            out.push((c.to_string(), true));
            i += 1;
        }
    }
    out
}

fn recase(s: &str, case: Case) -> String {
    let mut out = String::with_capacity(s.len());
    let (mut sentence, mut word) = (true, true);
    for (t, visible) in pieces(s) {
        if !visible {
            if t.eq_ignore_ascii_case("\\P") {
                word = true;
            }
            out.push_str(&t);
            continue;
        }
        let Some(c) = t.chars().next() else { continue };
        let up = |c: char| c.to_uppercase().collect::<String>();
        let low = |c: char| c.to_lowercase().collect::<String>();
        out.push_str(&match case {
            Case::Upper => up(c),
            Case::Lower => low(c),
            Case::Toggle if c.is_uppercase() => low(c),
            Case::Toggle => up(c),
            Case::Sentence if sentence && c.is_alphabetic() => up(c),
            Case::Title if word && c.is_alphabetic() => up(c),
            Case::Sentence | Case::Title => low(c),
        });
        if c.is_alphanumeric() {
            sentence = false;
            word = false;
        } else if c.is_whitespace() || c == '-' {
            word = true;
        }
        if matches!(c, '.' | '!' | '?') {
            sentence = true;
        }
    }
    out
}

fn run_tcase(s: &mut Session, p: &Value) -> Result<Value> {
    let case = match str_param(p, "case").map(str::to_ascii_lowercase).as_deref() {
        None | Some("upper") => Case::Upper,
        Some("lower") => Case::Lower,
        Some("sentence") => Case::Sentence,
        Some("title") => Case::Title,
        Some("toggle") => Case::Toggle,
        Some(o) => return Err(bad("tcase", format!("`case` must be sentence, lower, upper, title or toggle, not `{o}`"))),
    };
    let hs = super::targets(s, p)?;
    let d = s.doc()?;
    let hs = super::only(d, &hs, |k| {
        super::is_text(k) || matches!(k, EntityKind::Insert(i) if !i.attribs.is_empty()) || matches!(k, EntityKind::Dimension(dm) if !dm.text.trim().is_empty())
    });
    if hs.is_empty() {
        return Err(bad("tcase", "select text, multiline text, attributes or dimensions with their own text first"));
    }
    let d = s.doc_mut()?;
    for h in &hs {
        d.modify_entity(*h, |e| match &mut e.kind {
            EntityKind::Text(t) => t.value = recase(&t.value, case),
            EntityKind::AttDef(a) => a.text.value = recase(&a.text.value, case),
            EntityKind::MText(m) => m.contents = recase(&m.contents, case),
            EntityKind::Insert(i) => {
                for a in &mut i.attribs {
                    a.text.value = recase(&a.text.value, case);
                }
            }
            EntityKind::Dimension(dm) => dm.text = recase(&dm.text, case),
            _ => {}
        })?;
    }
    Ok(json!({ "changed": hs.len(), "message": format!("{} objects changed", hs.len()) }))
}

// ---------------- TCOUNT ----------------

fn fmt_number(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 { format!("{}", v as i64) } else { format!("{v}") }
}

fn run_tcount(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = texts("tcount", s, p)?;
    let start = f64_or(p, "start", 1.0);
    let step = f64_or(p, "step", 1.0);
    let mode = str_param(p, "mode").unwrap_or("prefix").to_ascii_lowercase();
    if !matches!(mode.as_str(), "overwrite" | "prefix" | "suffix" | "find") {
        return Err(bad("tcount", "`mode` must be overwrite, prefix, suffix or find"));
    }
    let find = str_param(p, "find").filter(|f| !f.is_empty()).unwrap_or("#").to_string();
    let sep = str_param(p, "separator").unwrap_or(" ").to_string();
    let d = s.doc()?;
    let mut items: Vec<(cadcraft_doc::Handle, Vec2)> =
        hs.iter().filter_map(|h| d.entity(*h).and_then(|e| text_frame(&e.kind)).map(|(_, at, _)| (*h, at))).collect();
    match str_param(p, "sort").map(str::to_ascii_lowercase).as_deref() {
        Some("x") => items.sort_by(|a, b| a.1.x.total_cmp(&b.1.x).then(b.1.y.total_cmp(&a.1.y))),
        Some("select") => {}
        _ => items.sort_by(|a, b| b.1.y.total_cmp(&a.1.y).then(a.1.x.total_cmp(&b.1.x))),
    }
    let d = s.doc_mut()?;
    for (i, (h, _)) in items.iter().enumerate() {
        let n = fmt_number(start + step * i as f64);
        let set = |old: &str| match mode.as_str() {
            "overwrite" => n.clone(),
            "suffix" => format!("{old}{sep}{n}"),
            "find" => old.replace(&find, &n),
            _ => format!("{n}{sep}{old}"),
        };
        d.modify_entity(*h, |e| match &mut e.kind {
            EntityKind::Text(t) => t.value = set(&t.value),
            EntityKind::AttDef(a) => a.text.value = set(&a.text.value),
            EntityKind::MText(m) => m.contents = set(&m.contents),
            _ => {}
        })?;
    }
    Ok(json!({ "count": items.len(), "message": format!("{} texts numbered", items.len()) }))
}

// ---------------- TORIENT ----------------

/// The angle a text at `r` reads best at: left to right, or bottom to top.
fn readable(r: f64) -> f64 {
    let a = r.rem_euclid(TAU);
    if a > FRAC_PI_2 + 1e-9 && a <= 3.0 * FRAC_PI_2 + 1e-9 { a - PI } else { a }
}

fn run_torient(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = texts("torient", s, p)?;
    let angle = p.get("angle").and_then(Value::as_f64).filter(|a| a.is_finite()).map(f64::to_radians);
    let d = s.doc()?;
    let mut turns = Vec::new();
    for h in hs {
        let Some(e) = d.entity(h) else { continue };
        let Some((r, _, _)) = text_frame(&e.kind) else { continue };
        let delta = (angle.unwrap_or_else(|| readable(r)) - r + PI).rem_euclid(TAU) - PI;
        if delta.abs() > 1e-9 {
            turns.push((h, Mat3::rotate_about(bounds_of(d, &e.kind).center(), delta)));
        }
    }
    for (h, m) in &turns {
        crate::cmd::modify::transform_entities(s, &[*h], m, false)?;
    }
    Ok(json!({ "changed": turns.len(), "message": format!("{} texts turned", turns.len()) }))
}

// ---------------- SCALETEXT ----------------

fn run_scaletext(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = texts("scaletext", s, p)?;
    let height = size_param("scaletext", p, "height", false)?;
    let factor = size_param("scaletext", p, "factor", false)?;
    if height.is_none() && factor.is_none() {
        return Err(bad("scaletext", "`height` or `factor` is required"));
    }
    let new = |old: f64| height.unwrap_or(old * factor.unwrap_or(1.0));
    let d = s.doc_mut()?;
    for h in &hs {
        d.modify_entity(*h, |e| match &mut e.kind {
            EntityKind::Text(t) => t.height = new(t.height),
            EntityKind::AttDef(a) => a.text.height = new(a.text.height),
            EntityKind::MText(m) => m.height = new(m.height),
            _ => {}
        })?;
    }
    Ok(json!({ "changed": hs.len(), "message": format!("{} texts scaled", hs.len()) }))
}

// ---------------- JUSTIFYTEXT ----------------

/// A justification: the text alignment and the multiline text attachment (1..=9) it stands for.
fn justification(j: &str) -> Option<(HAlign, VAlign, u8)> {
    Some(match j.trim().to_ascii_lowercase().as_str() {
        "l" | "left" | "start" => (HAlign::Left, VAlign::Baseline, 1),
        "c" | "center" => (HAlign::Center, VAlign::Baseline, 2),
        "r" | "right" => (HAlign::Right, VAlign::Baseline, 3),
        "m" | "middle" => (HAlign::Middle, VAlign::Baseline, 5),
        "tl" => (HAlign::Left, VAlign::Top, 1),
        "tc" => (HAlign::Center, VAlign::Top, 2),
        "tr" => (HAlign::Right, VAlign::Top, 3),
        "ml" => (HAlign::Left, VAlign::Middle, 4),
        "mc" => (HAlign::Center, VAlign::Middle, 5),
        "mr" => (HAlign::Right, VAlign::Middle, 6),
        "bl" => (HAlign::Left, VAlign::Bottom, 7),
        "bc" => (HAlign::Center, VAlign::Bottom, 8),
        "br" => (HAlign::Right, VAlign::Bottom, 9),
        _ => return None,
    })
}

/// Place a text by `p` (its insertion point, and the alignment point of justified text).
fn set_anchor(t: &mut Text, p: Vec2) {
    let z = t.insert.z;
    t.insert = p.to3(z);
    t.align_pt = if t.halign == HAlign::Left && t.valign == VAlign::Baseline { None } else { Some(p.to3(z)) };
}

fn place_by(k: &mut EntityKind, p: Vec2) {
    match k {
        EntityKind::Text(t) => set_anchor(t, p),
        EntityKind::AttDef(a) => set_anchor(&mut a.text, p),
        EntityKind::MText(m) => m.insert = p.to3(m.insert.z),
        _ => {}
    }
}

/// `k` justified by `j` where it is drawn now; `None` for aligned or fitted text.
fn rejustify(d: &cadcraft_doc::Drawing, k: &EntityKind, j: (HAlign, VAlign, u8)) -> Option<EntityKind> {
    let (r, p, _) = text_frame(k)?;
    let k0 = with_rotation(k, 0.0);
    let old = bounds_of(d, &k0);
    let mut k1 = k0;
    match &mut k1 {
        EntityKind::Text(t) | EntityKind::AttDef(cadcraft_doc::Attrib { text: t, .. }) => {
            if matches!(t.halign, HAlign::Aligned | HAlign::Fit) {
                return None;
            }
            t.halign = j.0;
            t.valign = j.1;
        }
        EntityKind::MText(m) => m.attach = j.2,
        _ => return None,
    }
    place_by(&mut k1, p);
    let new = bounds_of(d, &k1);
    if old.is_empty() || new.is_empty() {
        return Some(with_rotation(&k1, r));
    }
    place_by(&mut k1, (p + (old.min - new.min)).rotate_about(p, r));
    Some(with_rotation(&k1, r))
}

fn run_justifytext(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = texts("justifytext", s, p)?;
    let j = str_param(p, "justify")
        .and_then(justification)
        .ok_or_else(|| bad("justifytext", "`justify` must be left, center, right, middle, TL, TC, TR, ML, MC, MR, BL, BC or BR"))?;
    let d = s.doc()?;
    let new: Vec<_> = hs.iter().filter_map(|h| d.entity(*h).and_then(|e| rejustify(d, &e.kind, j)).map(|k| (*h, k))).collect();
    let d = s.doc_mut()?;
    for (h, k) in &new {
        d.modify_entity(*h, |e| e.kind = k.clone())?;
    }
    Ok(json!({ "changed": new.len(), "message": format!("{} texts justified", new.len()) }))
}

// ---------------- TEXTALIGN ----------------

fn run_textalign(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = texts("textalign", s, p)?;
    let Some((&first, rest)) = hs.split_first() else { return Err(bad("textalign", "select two or more texts")) };
    if rest.is_empty() {
        return Err(bad("textalign", "select two or more texts (the first is the reference)"));
    }
    let align = str_param(p, "align").unwrap_or("left").to_ascii_lowercase();
    let edge = |b: &Bounds2| match align.as_str() {
        "center" | "c" => b.center().x,
        "right" | "r" => b.max.x,
        _ => b.min.x,
    };
    let spacing = p.get("spacing").and_then(Value::as_f64).filter(|v| v.is_finite());
    let d = s.doc()?;
    let b0 = d.entity(first).map(|e| bounds_of(d, &e.kind)).unwrap_or_default();
    let x0 = edge(&b0);
    let mut moves = Vec::new();
    for (i, h) in rest.iter().enumerate() {
        let Some(e) = d.entity(*h) else { continue };
        let b = bounds_of(d, &e.kind);
        let dy = spacing.map_or(0.0, |sp| b0.min.y - sp * (i + 1) as f64 - b.min.y);
        moves.push((*h, Mat3::translate(Vec2::new(x0 - edge(&b), dy))));
    }
    for (h, m) in &moves {
        crate::cmd::modify::transform_entities(s, &[*h], m, false)?;
    }
    Ok(json!({ "changed": moves.len(), "message": format!("{} texts aligned", moves.len()) }))
}

// ---------------- TEXTMASK ----------------

pub(super) const MASK_APP: &str = "CADCRAFT_TEXTMASK";

/// Erase the wipeouts TEXTMASK put behind the texts `hs`.
fn remove_masks(s: &mut Session, hs: &[cadcraft_doc::Handle]) -> Result<usize> {
    let set: HashSet<String> = hexes(hs).into_iter().collect();
    let space = s.space();
    let d = s.doc()?;
    let found: Vec<_> = d
        .space(&space)
        .into_iter()
        .flat_map(|st| st.iter())
        .filter(|e| {
            matches!(e.kind, EntityKind::Wipeout(_))
                && cadcraft_doc::xdata_of(&e.common.xdata, MASK_APP).is_some_and(|g| g.iter().any(|t| t.code == 1005 && set.contains(t.value.trim())))
        })
        .map(|e| e.handle)
        .collect();
    if found.is_empty() {
        return Ok(0);
    }
    crate::cmd::modify::erase_kept(s, &found)
}

fn run_textmask(s: &mut Session, p: &Value) -> Result<Value> {
    if bool_or(p, "unmask", false) {
        return run_textunmask(s, p);
    }
    let hs = texts("textmask", s, p)?;
    let offset = f64_or(p, "offset", 0.35).clamp(0.0, 10.0);
    remove_masks(s, &hs)?;
    let space = s.space();
    let mut n = 0;
    for h in &hs {
        let d = s.doc()?;
        let Some(e) = d.entity(*h).cloned() else { continue };
        if let EntityKind::MText(_) = e.kind {
            s.doc_mut()?.modify_entity(*h, |e| {
                if let EntityKind::MText(m) = &mut e.kind {
                    m.background = Some(MTextBackground { mask: 3, color: None, scale: (1.0 + 2.0 * offset).clamp(1.0, 5.0) });
                }
            })?;
            n += 1;
            continue;
        }
        let Some((b, r, pivot)) = text_box(d, &e.kind) else { continue };
        let Some((_, _, height)) = text_frame(&e.kind) else { continue };
        let m = offset * height;
        let grown = Bounds2::new(b.min - Vec2::new(m, m), b.max + Vec2::new(m, m));
        let w = s.add_entity(EntityKind::Wipeout(Wipeout { boundary: corners(&grown, r, pivot).to_vec() }))?;
        let d = s.doc_mut()?;
        d.modify_entity(w, |we| {
            we.common.layer.clone_from(&e.common.layer);
            cadcraft_doc::set_xdata_app(&mut we.common.xdata, MASK_APP, Some(&[RawTag { code: 1005, value: h.hex() }]));
        })?;
        if let Some(st) = d.space_mut(&space) {
            st.move_next_to(w, *h, false);
        }
        n += 1;
    }
    Ok(json!({ "masked": n, "message": format!("{n} texts masked") }))
}

fn run_textunmask(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = texts("textunmask", s, p)?;
    let removed = remove_masks(s, &hs)?;
    let d = s.doc_mut()?;
    let mut n = removed;
    for h in &hs {
        d.modify_entity(*h, |e| {
            if let EntityKind::MText(m) = &mut e.kind
                && m.background.take().is_some()
            {
                n += 1;
            }
        })?;
    }
    Ok(json!({ "unmasked": n, "message": format!("{n} masks removed") }))
}

// ---------------- TCIRCLE ----------------

fn run_tcircle(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = texts("tcircle", s, p)?;
    let offset = f64_or(p, "offset", 0.35).clamp(0.0, 10.0);
    let shape = str_param(p, "shape").unwrap_or("circle").to_ascii_lowercase();
    let constant = str_param(p, "size").is_some_and(|v| v.eq_ignore_ascii_case("constant"));
    let d = s.doc()?;
    let boxes: Vec<(Bounds2, f64, Vec2, f64)> = hs
        .iter()
        .filter_map(|h| {
            let e = d.entity(*h)?;
            let (b, r, pivot) = text_box(d, &e.kind)?;
            Some((b, r, pivot, text_frame(&e.kind)?.2))
        })
        .collect();
    let (mw, mh) = boxes.iter().fold((0.0f64, 0.0f64), |(w, h), (b, ..)| (w.max(b.width()), h.max(b.height())));
    let mut made = Vec::new();
    for (b, r, pivot, height) in boxes {
        let m = offset * height;
        let c = b.center();
        let (hw, hh) = if constant { (mw / 2.0 + m, mh / 2.0 + m) } else { (b.width() / 2.0 + m, b.height() / 2.0 + m) };
        let g = Bounds2::new(c - Vec2::new(hw, hh), c + Vec2::new(hw, hh));
        let k = match shape.as_str() {
            "rectangle" | "rect" | "r" => lwpoly(corners(&g, r, pivot).iter().map(|q| PolyVertex::new(*q)).collect(), true),
            "slot" | "s" if hw > hh => {
                let pts = [
                    (Vec2::new(g.min.x + hh, g.min.y), 0.0),
                    (Vec2::new(g.max.x - hh, g.min.y), 1.0),
                    (Vec2::new(g.max.x - hh, g.max.y), 0.0),
                    (Vec2::new(g.min.x + hh, g.max.y), 1.0),
                ];
                lwpoly(pts.iter().map(|(q, bulge)| PolyVertex::with_bulge(q.rotate_about(pivot, r), *bulge)).collect(), true)
            }
            _ => circle(c.rotate_about(pivot, r), hw.hypot(hh)),
        };
        made.push(s.add_entity(k)?);
    }
    Ok(json!({ "handles": hexes(&made), "message": format!("{} texts enclosed", made.len()) }))
}

// ---------------- ARCTEXT ----------------

fn run_arctext(s: &mut Session, p: &Value) -> Result<Value> {
    let h = super::picked("arctext", s, p)?.first().copied().ok_or_else(|| bad("arctext", "`handle` (an arc) is required"))?;
    let text = str_param(p, "text").filter(|t| !t.trim().is_empty()).ok_or_else(|| bad("arctext", "`text` is required"))?.to_string();
    let d = s.doc()?;
    let (c, r, a0, a1) = match d.entity(h).map(|e| &e.kind) {
        Some(EntityKind::Arc(a)) => (a.center.xy(), a.radius, a.start, a.end),
        Some(EntityKind::Circle(ci)) => (ci.center.xy(), ci.radius, FRAC_PI_2 - PI, FRAC_PI_2 + PI),
        _ => return Err(bad("arctext", "the object must be an arc or a circle")),
    };
    let span = {
        let v = (a1 - a0).rem_euclid(TAU);
        if v < 1e-12 { TAU } else { v }
    };
    let height = size_param("arctext", p, "height", false)?.unwrap_or_else(|| d.header.f64("TEXTSIZE", 2.5));
    let offset = f64_or(p, "offset", 0.0);
    let inside = str_param(p, "side").is_some_and(|v| v.eq_ignore_ascii_case("inside"));
    let rad = if inside { r - offset } else { r + offset };
    if !(rad > height * 0.1) {
        return Err(bad("arctext", "the text does not fit inside the arc"));
    }
    let mut base = match crate::cmd::draw::text::make_text(s, c, "x", height, 0.0, (HAlign::Center, VAlign::Baseline)) {
        EntityKind::Text(t) => t,
        _ => return Err(bad("arctext", "could not make the text")),
    };
    if let Some(st) = str_param(p, "style") {
        base.style = s.doc()?.text_style(st).map(|t| t.name.clone()).ok_or_else(|| bad("arctext", format!("no text style `{st}`")))?;
    }
    let d = s.doc()?;
    let w = |v: &str| cadcraft_render::place_text_entity(d, &base, v).1.width();
    let pad = w("xx");
    let widths: Vec<f64> = text.chars().map(|ch| (w(&format!("x{ch}x")) - pad).max(height * 0.2)).collect();
    let total = widths.iter().sum::<f64>() / rad;
    if total > span + 1e-9 && span < TAU - 1e-9 {
        s.echo("The text is longer than the arc; it runs past the arc's ends.");
    }
    let n = widths.len();
    let align = str_param(p, "align").unwrap_or("center").to_ascii_lowercase();
    let gap = if align == "fit" && n > 1 { ((span - total) / (n - 1) as f64).max(0.0) } else { 0.0 };
    // Outside the text runs clockwise (reading over the top), inside counter-clockwise.
    let dir = if inside { 1.0 } else { -1.0 };
    let (lo, hi) = (a0, a0 + span);
    let mid = a0 + span / 2.0;
    let begin = match (align.as_str(), inside) {
        ("left" | "fit", false) => hi,
        ("left" | "fit", true) => lo,
        ("right", false) => lo + total,
        ("right", true) => hi - total,
        _ => mid - dir * total / 2.0,
    };
    let mut at = begin;
    let mut made = Vec::new();
    for (ch, cw) in text.chars().zip(widths) {
        let th = at + dir * cw / rad / 2.0;
        let mut t = base.clone();
        t.value = ch.to_string();
        t.rotation = if inside { th + FRAC_PI_2 } else { th - FRAC_PI_2 };
        set_anchor(&mut t, c + Vec2::from_angle(th) * rad);
        at += dir * (cw / rad + gap);
        if !ch.is_whitespace() {
            made.push(s.add_entity(EntityKind::Text(t))?);
        }
    }
    s.set_selection(made.clone());
    Ok(json!({ "handles": hexes(&made), "message": format!("{} characters placed along the arc", made.len()) }))
}

// ---------------- TXTEXP ----------------

fn run_txtexp(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = texts("txtexp", s, p)?;
    let space = s.space();
    let opts = cadcraft_render::Options { linetypes: false, ..Default::default() };
    let mut made = Vec::new();
    let mut done = Vec::new();
    for h in hs {
        let d = s.doc()?;
        let Some(e) = d.entity(h).cloned() else { continue };
        let list = cadcraft_render::build_entities(d, std::iter::once(e.as_ref()), &opts);
        let mut kinds = Vec::new();
        for pr in &list.prims {
            match pr.kind {
                cadcraft_render::Kind::Polyline => {
                    let pts = list.points(pr);
                    if pts.len() < 2 {
                        continue;
                    }
                    let closed = pts.len() > 3 && pts.first().zip(pts.last()).is_some_and(|(a, b)| a.near(*b, 1e-9));
                    let keep = if closed { pts.len() - 1 } else { pts.len() };
                    kinds.push(lwpoly(pts.iter().take(keep).map(|q| PolyVertex::new(*q)).collect(), closed));
                }
                cadcraft_render::Kind::Tris | cadcraft_render::Kind::Mask => {
                    for o in list.fill_outlines(pr) {
                        if o.len() >= 3 {
                            kinds.push(lwpoly(o.iter().map(|q| PolyVertex::new(*q)).collect(), true));
                        }
                    }
                }
                _ => {}
            }
        }
        if kinds.is_empty() {
            continue;
        }
        let mut common = e.common.clone();
        common.xdata.clear();
        common.anno_scales.clear();
        let d = s.doc_mut()?;
        for k in kinds {
            made.push(d.add(&space, common.clone(), k)?);
        }
        done.push(h);
    }
    crate::cmd::modify::erase_kept(s, &done)?;
    Ok(json!({ "handles": hexes(&made), "message": format!("{} texts exploded into {} polylines", done.len(), made.len()) }))
}
