//! FIELD and UPDATEFIELD, HYPERLINK and SHOWURLS, FILTER, GCEN, SUPERHATCH, DIMCENTER,
//! DIMUPDATE, PLAN and ETRANSMIT.

use std::f64::consts::TAU;

use cadcraft_doc::{ClipBoundary, Drawing, Entity, EntityKind, Handle, HVal, Insert, MText, Point, RawTag};
use cadcraft_geom::{Bounds2, Vec2, Vec3};
use serde_json::{Map, Value, json};

use super::super::curves::Chain;
use super::super::helpers::{line, v3};
use super::super::{CommandSpec, bad, bool_or, f64_or, point_param, point_req, size_param, str_param, targets};
use super::{Ask, Q, SelectAsk, ask, bounds_of, format_date, hexes, local_now, picked, wild};
use crate::{Result, Session};

const HYPERLINK_ASK: &[Ask] = &[ask("url", "Enter hyperlink (empty removes it)", Q::Text, ""), ask("description", "Description", Q::Text, "")];
const FILTER_ASK: &[Ask] = &[ask("expr", "Filter (e.g. type=circle & layer=Kontur & radius>5)", Q::Text, "")];
const GCEN_ASK: &[Ask] = &[ask("point", "Place a point at the centroid?", Q::Kw(&["Yes", "No"]), "Yes")];
const PLAN_ASK: &[Ask] = &[ask("ucs", "Enter an option", Q::Kw(&["Current", "World"]), "Current")];

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("field", "Field...", run_field)
            .menu(&["Insert", "Field..."])
            .params(
                "{at: [x,y], field: date|time|filename|filepath|sysvar|objprop|custom, format? (date/time, e.g. dd.MM.yyyy HH:mm), name? (sysvar: a variable such as DIMSCALE), handle? + prop?: area|perimeter|length|radius|diameter|layer|block (objprop), value? (custom), precision? (decimals, default LUPREC), factor? (multiplies numbers), prefix?, suffix?, height? (TEXTSIZE)}",
            ),
        CommandSpec::new("updatefield", "Update Fields", run_updatefield)
            .menu(&["Tools", "Update Fields"])
            .params("{handles?} (default: every field of the current space)")
            .interactive(|_| SelectAsk::boxed("UPDATEFIELD", run_updatefield, false, &[])),
        CommandSpec::new("hyperlink", "Hyperlink...", run_hyperlink)
            .menu(&["Insert", "Hyperlink..."])
            .params("{handles?, url (empty removes the hyperlink), description?}")
            .interactive(|_| SelectAsk::boxed("HYPERLINK", run_hyperlink, true, HYPERLINK_ASK)),
        CommandSpec::new("showurls", "Show URLs", run_showurls)
            .menu(&["Express", "Web", "Show URLs"])
            .params("{} → {links: [{handle, url, description}]} (the hyperlinks of the current space)")
            .noundo()
            .interactive(|_| SelectAsk::boxed("SHOWURLS", run_showurls, false, &[])),
        CommandSpec::new("filter", "Filter", run_filter)
            .menu(&["Tools", "Filter"])
            .alias(&["fi"])
            .params(
                "{expr: \"type=circle & layer=0 & radius>5\" (conditions joined by & (and) or | (or); =, !=, <, >, <=, >=; * and ? wildcards; properties type, layer, color, linetype, lineweight, block, style, text, height, radius, length, area, closed, handle), handles? (filter these; default the whole current space), add?: false}",
            )
            .noundo()
            .interactive(|_| SelectAsk::boxed("FILTER", run_filter, false, FILTER_ASK)),
        CommandSpec::new("gcen", "Geometric Center", run_gcen)
            .menu(&["Express", "Draw", "Geometric Center"])
            .params("{handle? (a closed polyline, circle, ellipse or spline), point?: true (place a point there)}")
            .interactive(|_| SelectAsk::boxed("GCEN", run_gcen, true, GCEN_ASK)),
        CommandSpec::new("superhatch", "Super Hatch...", run_superhatch)
            .menu(&["Express", "Draw", "Super Hatch..."])
            .params("{boundary (handle of a closed polyline, circle, ellipse or spline; default the selection), block, scale? (1), rotation? (degrees), spacing?: [dx,dy] (default the block's size), clip?: true (references across the boundary are clipped to it)}"),
        CommandSpec::new("dimcenter", "Center Mark (DIMCEN)", run_dimcenter)
            .menu(&["Dimension", "Center Mark (DIMCEN)"])
            .alias(&["dce"])
            .params("{handles? (circles and arcs), size? (default DIMCEN × DIMSCALE; negative adds center lines)}")
            .interactive(|_| SelectAsk::boxed("DIMCENTER", run_dimcenter, true, &[])),
        CommandSpec::new("dimupdate", "Update Dimensions", run_dimupdate)
            .menu(&["Dimension", "Update"])
            .params("{handles?} (the dimensions take the current dimension style and its overrides)")
            .interactive(|_| SelectAsk::boxed("DIMUPDATE", run_dimupdate, true, &[])),
        CommandSpec::new("plan", "Plan View", run_plan)
            .menu(&["View", "3D Views", "Plan View"])
            .params("{ucs?: current|world} (World also returns to the World UCS; then zooms to the extents)")
            .interactive(|_| SelectAsk::boxed("PLAN", run_plan, false, PLAN_ASK)),
        CommandSpec::new("etransmit", "eTransmit...", run_etransmit)
            .menu(&["File", "eTransmit..."])
            .params("{} → {files: [{kind: xref|image, name, path, found}]} (the files the drawing needs; the application packs them with the drawing)")
            .noundo(),
    ]
}

// ---------------- FIELD ----------------

pub(super) const FIELD_APP: &str = "CADCRAFT_FIELD";

/// A number with `precision` decimals.
fn fmt_num(s: &Session, v: f64, p: &Value) -> String {
    let prec = p.get("precision").and_then(Value::as_u64).map_or_else(|| s.doc().map_or(4, |d| d.header.i64("LUPREC", 4)).clamp(0, 8) as usize, |v| v.min(8) as usize);
    format!("{:.*}", prec, v * f64_or(p, "factor", 1.0))
}

/// The text of a field.
fn eval_field(s: &Session, p: &Value) -> Result<String> {
    let kind = str_param(p, "field").unwrap_or("date").to_ascii_lowercase();
    let value = match kind.as_str() {
        "date" => format_date(str_param(p, "format").unwrap_or("dd.MM.yyyy"), local_now()),
        "time" => format_date(str_param(p, "format").unwrap_or("HH:mm"), local_now()),
        "filename" | "filepath" => {
            let st = s.state()?;
            match (&st.path, kind.as_str()) {
                (Some(path), "filepath") => path.clone(),
                (Some(path), _) => std::path::Path::new(path).file_name().map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned()),
                (None, _) => st.title.clone(),
            }
        }
        "sysvar" => {
            let name = str_param(p, "name").ok_or_else(|| bad("field", "`name` (a system variable) is required"))?.to_ascii_uppercase();
            match s.doc()?.header.get(&name) {
                Some(HVal::Int(i)) => i.to_string(),
                Some(HVal::Real(r)) => fmt_num(s, *r, p),
                Some(HVal::Str(t)) => t.clone(),
                Some(HVal::Point(q)) => format!("{}, {}", fmt_num(s, q.x, p), fmt_num(s, q.y, p)),
                None => return Err(bad("field", format!("no system variable `{name}` in this drawing"))),
            }
        }
        "objprop" | "object" => {
            let h = targets(s, p)?.first().copied().ok_or_else(|| bad("field", "`handle` (the object) is required"))?;
            let d = s.doc()?;
            let e = d.entity(h).ok_or_else(|| bad("field", "the object of the field no longer exists"))?;
            let prop = str_param(p, "prop").unwrap_or("area").to_ascii_lowercase();
            match (prop.as_str(), &e.kind) {
                ("layer", _) => e.common.layer.clone(),
                ("block" | "name", EntityKind::Insert(i)) => i.block.clone(),
                ("radius", EntityKind::Circle(c)) => fmt_num(s, c.radius, p),
                ("radius", EntityKind::Arc(a)) => fmt_num(s, a.radius, p),
                ("diameter", EntityKind::Circle(c)) => fmt_num(s, 2.0 * c.radius, p),
                ("diameter", EntityKind::Arc(a)) => fmt_num(s, 2.0 * a.radius, p),
                ("length", k) => fmt_num(s, Chain::of(k).ok_or_else(|| bad("field", "the object has no length"))?.len(), p),
                ("area", _) => fmt_num(s, super::super::inquiry::object_area(s, h)?.0, p),
                ("perimeter", _) => fmt_num(s, super::super::inquiry::object_area(s, h)?.1, p),
                _ => return Err(bad("field", format!("the object has no property `{prop}`"))),
            }
        }
        "custom" | "text" => str_param(p, "value").unwrap_or("").to_string(),
        o => return Err(bad("field", format!("unknown field `{o}` (date, time, filename, filepath, sysvar, objprop or custom)"))),
    };
    Ok(format!("{}{value}{}", str_param(p, "prefix").unwrap_or(""), str_param(p, "suffix").unwrap_or("")))
}

fn mtext_escape(t: &str) -> String {
    t.replace('\\', "\\\\").replace('{', "\\{").replace('}', "\\}").replace('\n', "\\P")
}

/// The field definition kept with the text: its parameters as JSON in 1000 groups.
fn field_xdata(spec: &Value) -> Vec<RawTag> {
    let text = spec.to_string();
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in text.chars() {
        if cur.len() + c.len_utf8() > 240 {
            out.push(RawTag { code: 1000, value: std::mem::take(&mut cur) });
        }
        cur.push(c);
    }
    out.push(RawTag { code: 1000, value: cur });
    out
}

fn field_spec(e: &Entity) -> Option<Value> {
    let g = cadcraft_doc::xdata_of(&e.common.xdata, FIELD_APP)?;
    let text: String = g.iter().filter(|t| t.code == 1000).map(|t| t.value.as_str()).collect();
    serde_json::from_str(&text).ok()
}

fn run_field(s: &mut Session, p: &Value) -> Result<Value> {
    let at = point_req("field", p, "at")?;
    let mut spec = Map::new();
    for k in ["field", "format", "name", "handle", "prop", "value", "precision", "factor", "prefix", "suffix"] {
        if let Some(v) = p.get(k).filter(|v| !v.is_null()) {
            spec.insert(k.into(), v.clone());
        }
    }
    if let (None, Some(h)) = (spec.get("handle"), s.selection().first()) {
        spec.insert("handle".into(), json!(h.hex()));
    }
    let spec = Value::Object(spec);
    let text = eval_field(s, &spec)?;
    let d = s.doc()?;
    let height = size_param("field", p, "height", false)?.unwrap_or_else(|| d.header.f64("TEXTSIZE", 2.5));
    let m = MText {
        insert: v3(at),
        height,
        width: 0.0,
        attach: 1,
        rotation: 0.0,
        style: d.header.str("TEXTSTYLE", "Standard"),
        contents: mtext_escape(&text),
        line_spacing: 1.0,
        line_spacing_exact: false,
        columns: None,
        background: None,
    };
    let h = s.add_entity(EntityKind::MText(m))?;
    s.doc_mut()?.modify_entity(h, |e| cadcraft_doc::set_xdata_app(&mut e.common.xdata, FIELD_APP, Some(&field_xdata(&spec))))?;
    Ok(json!({ "handle": h.hex(), "text": text, "message": format!("Field: {text}") }))
}

fn run_updatefield(s: &mut Session, p: &Value) -> Result<Value> {
    let d = s.doc()?;
    let given = targets(s, p)?;
    let hs: Vec<Handle> = if given.is_empty() {
        let space = s.space();
        d.space(&space).into_iter().flat_map(|st| st.iter()).map(|e| e.handle).collect()
    } else {
        given
    };
    let fields: Vec<(Handle, Value)> = hs.iter().filter_map(|h| d.entity(*h).and_then(|e| field_spec(e)).map(|v| (*h, v))).collect();
    let mut new = Vec::new();
    let mut failed = 0;
    for (h, spec) in &fields {
        match eval_field(s, spec) {
            Ok(t) => new.push((*h, t)),
            Err(_) => failed += 1,
        }
    }
    let d = s.doc_mut()?;
    let mut changed = 0;
    for (h, t) in &new {
        d.modify_entity(*h, |e| match &mut e.kind {
            EntityKind::MText(m) if m.contents != mtext_escape(t) => {
                m.contents = mtext_escape(t);
                changed += 1;
            }
            EntityKind::Text(x) if x.value != *t => {
                x.value.clone_from(t);
                changed += 1;
            }
            _ => {}
        })?;
    }
    let mut msg = format!("{} fields found, {changed} updated", fields.len());
    if failed > 0 {
        msg.push_str(&format!(", {failed} could not be evaluated"));
    }
    Ok(json!({ "fields": fields.len(), "changed": changed, "message": msg }))
}

// ---------------- HYPERLINK ----------------

/// AutoCAD keeps an object's hyperlink in `PE_URL` xdata: the address, then the description.
const URL_APP: &str = "PE_URL";

pub(super) fn hyperlink_of(e: &Entity) -> Option<(String, String)> {
    let g = cadcraft_doc::xdata_of(&e.common.xdata, URL_APP)?;
    let mut strs = g.iter().filter(|t| t.code == 1000).map(|t| t.value.clone());
    let url = strs.next()?;
    Some((url, strs.next().unwrap_or_default()))
}

fn run_hyperlink(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = picked("hyperlink", s, p)?;
    let url = str_param(p, "url").map(str::trim).unwrap_or("").to_string();
    let desc = str_param(p, "description").map(str::trim).unwrap_or("").to_string();
    let groups = vec![
        RawTag { code: 1000, value: url.clone() },
        RawTag { code: 1002, value: "{".into() },
        RawTag { code: 1000, value: desc.clone() },
        RawTag { code: 1002, value: "}".into() },
    ];
    if url.len() > 2000 || desc.len() > 250 {
        return Err(bad("hyperlink", "the address or the description is too long"));
    }
    let d = s.doc_mut()?;
    for h in &hs {
        d.modify_entity(*h, |e| cadcraft_doc::set_xdata_app(&mut e.common.xdata, URL_APP, (!url.is_empty()).then_some(groups.as_slice())))?;
    }
    let msg = if url.is_empty() { format!("Hyperlink removed from {} objects", hs.len()) } else { format!("Hyperlink {url} attached to {} objects", hs.len()) };
    Ok(json!({ "handles": hexes(&hs), "url": url, "message": msg }))
}

fn run_showurls(s: &mut Session, _p: &Value) -> Result<Value> {
    let d = s.doc()?;
    let space = s.space();
    let links: Vec<Value> = d
        .space(&space)
        .into_iter()
        .flat_map(|st| st.iter())
        .filter_map(|e| hyperlink_of(e).map(|(u, desc)| json!({ "handle": e.handle.hex(), "url": u, "description": desc })))
        .collect();
    let msg = if links.is_empty() {
        "No hyperlinks in this space.".to_string()
    } else {
        links.iter().map(|l| format!("{}  {}", l["handle"].as_str().unwrap_or(""), l["url"].as_str().unwrap_or(""))).collect::<Vec<_>>().join("\n")
    };
    Ok(json!({ "links": links, "message": msg }))
}

// ---------------- FILTER ----------------

/// The type names an object answers to in FILTER (the first is its own).
pub(super) fn type_names(k: &EntityKind) -> &'static [&'static str] {
    match k {
        EntityKind::Line(_) => &["line"],
        EntityKind::Point(_) => &["point"],
        EntityKind::Circle(_) => &["circle"],
        EntityKind::Arc(_) => &["arc"],
        EntityKind::Ellipse(_) => &["ellipse"],
        EntityKind::LwPolyline(_) => &["lwpolyline", "polyline", "pline"],
        EntityKind::Polyline3d(_) => &["polyline", "3dpoly"],
        EntityKind::Spline(_) => &["spline"],
        EntityKind::Helix(_) => &["helix"],
        EntityKind::Ray(_) => &["ray"],
        EntityKind::XLine(_) => &["xline"],
        EntityKind::Text(_) => &["text", "dtext"],
        EntityKind::MText(_) => &["mtext"],
        EntityKind::AttDef(_) => &["attdef"],
        EntityKind::Insert(_) => &["insert", "block"],
        EntityKind::Dimension(_) => &["dimension", "dim"],
        EntityKind::MLine(_) => &["mline"],
        EntityKind::Leader(_) => &["leader"],
        EntityKind::MLeader(_) => &["mleader", "multileader"],
        EntityKind::Hatch(_) => &["hatch"],
        EntityKind::Solid(_) => &["solid"],
        EntityKind::Trace(_) => &["trace"],
        EntityKind::Face3d(_) => &["3dface"],
        EntityKind::PolyfaceMesh(_) => &["polyfacemesh", "mesh"],
        EntityKind::Region(_) => &["region"],
        EntityKind::Viewport(_) => &["viewport"],
        EntityKind::Image(_) => &["image"],
        EntityKind::Wipeout(_) => &["wipeout"],
        EntityKind::Table(_) => &["table"],
        EntityKind::Tolerance(_) => &["tolerance"],
        EntityKind::Unknown(_) => &["unknown", "proxy"],
    }
}

/// An object's property as FILTER compares it.
fn prop_value(s: &Session, e: &Entity, prop: &str) -> Option<String> {
    let n = |v: f64| Some(format!("{v}"));
    match (prop, &e.kind) {
        ("type", k) => type_names(k).first().map(|t| t.to_string()),
        ("layer", _) => Some(e.common.layer.clone()),
        ("color" | "colour", _) => Some(e.common.color.name()),
        ("linetype", _) => Some(e.common.linetype.clone()),
        ("lineweight", _) => Some(e.common.lineweight.name()),
        ("handle", _) => Some(e.handle.hex()),
        ("block" | "name", EntityKind::Insert(i)) => Some(i.block.clone()),
        ("style", EntityKind::Text(t)) => Some(t.style.clone()),
        ("style", EntityKind::MText(m)) => Some(m.style.clone()),
        ("style", EntityKind::Dimension(d)) => Some(d.style.clone()),
        ("text" | "value", EntityKind::Text(t)) => Some(t.value.clone()),
        ("text" | "value", EntityKind::MText(m)) => Some(m.contents.clone()),
        ("height", EntityKind::Text(t)) => n(t.height),
        ("height", EntityKind::MText(m)) => n(m.height),
        ("radius", EntityKind::Circle(c)) => n(c.radius),
        ("radius", EntityKind::Arc(a)) => n(a.radius),
        ("diameter", EntityKind::Circle(c)) => n(2.0 * c.radius),
        ("closed", EntityKind::LwPolyline(p)) => Some(p.closed.to_string()),
        ("closed", EntityKind::Circle(_)) => Some("true".into()),
        ("length", k) => Chain::of(k).map(|c| format!("{}", c.len())),
        ("area", _) => super::super::inquiry::object_area(s, e.handle).ok().map(|a| format!("{}", a.0)),
        _ => None,
    }
}

struct Cond {
    prop: String,
    op: &'static str,
    value: String,
}

fn parse_cond(t: &str) -> Option<Cond> {
    for op in ["!=", "<>", "<=", ">=", "=", "<", ">"] {
        if let Some(i) = t.find(op) {
            let prop = t.get(..i)?.trim().to_ascii_lowercase();
            let value = t.get(i + op.len()..)?.trim().trim_matches('"').to_string();
            if prop.is_empty() {
                return None;
            }
            return Some(Cond { prop, op: if op == "<>" { "!=" } else { op }, value });
        }
    }
    None
}

fn holds(s: &Session, e: &Entity, c: &Cond) -> bool {
    if c.prop == "type" {
        let hit = type_names(&e.kind).iter().any(|t| wild(&c.value, t));
        return if c.op == "!=" { !hit } else { hit };
    }
    let Some(v) = prop_value(s, e, &c.prop) else { return c.op == "!=" };
    let nums = super::number(&v).zip(super::number(&c.value));
    match (c.op, nums) {
        ("=", Some((a, b))) => (a - b).abs() <= 1e-9 * b.abs().max(1.0),
        ("!=", Some((a, b))) => (a - b).abs() > 1e-9 * b.abs().max(1.0),
        ("<", Some((a, b))) => a < b,
        (">", Some((a, b))) => a > b,
        ("<=", Some((a, b))) => a <= b + 1e-12,
        (">=", Some((a, b))) => a + 1e-12 >= b,
        ("=", None) => wild(&c.value, &v),
        ("!=", None) => !wild(&c.value, &v),
        ("<", None) => v.to_lowercase() < c.value.to_lowercase(),
        (">", None) => v.to_lowercase() > c.value.to_lowercase(),
        ("<=", None) => v.to_lowercase() <= c.value.to_lowercase(),
        _ => v.to_lowercase() >= c.value.to_lowercase(),
    }
}

fn run_filter(s: &mut Session, p: &Value) -> Result<Value> {
    let expr = str_param(p, "expr").map(str::trim).filter(|e| !e.is_empty()).ok_or_else(|| bad("filter", "`expr` is required, e.g. type=circle & radius>5"))?;
    let mut any: Vec<Vec<Cond>> = Vec::new();
    for alt in expr.split('|') {
        let mut all = Vec::new();
        for c in alt.split('&').map(str::trim).filter(|c| !c.is_empty()) {
            all.push(parse_cond(c).ok_or_else(|| bad("filter", format!("cannot read the condition `{c}` (property, operator, value)")))?);
        }
        if !all.is_empty() {
            any.push(all);
        }
    }
    let d = s.doc()?;
    let space = s.space();
    let pool: Vec<Handle> = match p.get("handles") {
        Some(Value::Array(_)) => targets(s, p)?,
        _ => d.space(&space).into_iter().flat_map(|st| st.iter()).filter(|e| d.is_visible(e)).map(|e| e.handle).collect(),
    };
    let hits: Vec<Handle> = pool.into_iter().filter(|h| d.entity(*h).is_some_and(|e| any.iter().any(|all| all.iter().all(|c| holds(s, e, c))))).collect();
    let mut sel = if bool_or(p, "add", false) { s.selection() } else { Vec::new() };
    sel.extend(hits.iter().copied());
    s.set_selection(sel);
    Ok(json!({ "handles": hexes(&hits), "count": hits.len(), "message": format!("{} objects selected", hits.len()) }))
}

// ---------------- GCEN ----------------

/// The area and centroid of a polygon.
fn centroid(poly: &[Vec2]) -> Option<(f64, Vec2)> {
    let (mut a, mut cx, mut cy) = (0.0, 0.0, 0.0);
    let o = *poly.first()?;
    for (i, p) in poly.iter().enumerate() {
        let q = poly.get((i + 1) % poly.len())?;
        let (p, q) = (*p - o, *q - o);
        let cr = p.x * q.y - q.x * p.y;
        a += cr;
        cx += (p.x + q.x) * cr;
        cy += (p.y + q.y) * cr;
    }
    (a.abs() > 1e-18).then(|| (a.abs() / 2.0, o + Vec2::new(cx / (3.0 * a), cy / (3.0 * a))))
}

fn outline(k: &EntityKind) -> Option<Vec<Vec2>> {
    cadcraft_render::clip::boundary_polygon(k)
}

fn run_gcen(s: &mut Session, p: &Value) -> Result<Value> {
    let h = picked("gcen", s, p)?.first().copied().ok_or_else(|| bad("gcen", "select a closed object"))?;
    let d = s.doc()?;
    let k = d.entity(h).map(|e| e.kind.clone()).ok_or_else(|| bad("gcen", "no such object"))?;
    let (area, c) = outline(&k).and_then(|poly| centroid(&poly)).ok_or_else(|| bad("gcen", "the object is not a closed polyline, circle, ellipse or spline"))?;
    let place = match p.get("point") {
        Some(Value::String(v)) => !v.to_ascii_lowercase().starts_with('n'),
        Some(v) => v.as_bool().unwrap_or(true),
        None => true,
    };
    let pt = if place { Some(s.add_entity(EntityKind::Point(Point { p: v3(c), angle: 0.0 }))?.hex()) } else { None };
    Ok(json!({ "centroid": [c.x, c.y], "area": area, "point": pt, "message": format!("Centroid: {:.4}, {:.4}", c.x, c.y) }))
}

// ---------------- SUPERHATCH ----------------

fn run_superhatch(s: &mut Session, p: &Value) -> Result<Value> {
    let bh = match p.get("boundary") {
        Some(v) => targets(s, &json!({ "handle": v }))?.first().copied(),
        None => s.selection().first().copied(),
    }
    .ok_or_else(|| bad("superhatch", "`boundary` (a closed object) is required"))?;
    let name = str_param(p, "block").ok_or_else(|| bad("superhatch", "`block` is required"))?;
    let d = s.doc()?;
    let block = d.block(name).ok_or_else(|| bad("superhatch", format!("no block `{name}`")))?;
    let (name, base) = (block.name.clone(), block.base.xy());
    let poly = d.entity(bh).and_then(|e| outline(&e.kind)).ok_or_else(|| bad("superhatch", "the boundary must be a closed polyline, circle, ellipse or spline"))?;
    let scale = size_param("superhatch", p, "scale", false)?.unwrap_or(1.0);
    let rot = f64_or(p, "rotation", 0.0).to_radians();
    let probe = |at: Vec2| Insert {
        block: name.clone(),
        insert: v3(at),
        scale: Vec3::new(scale, scale, 1.0),
        rotation: rot,
        attribs: Vec::new(),
        cols: 1,
        rows: 1,
        col_spacing: 0.0,
        row_spacing: 0.0,
        clip: None,
    };
    let bb = bounds_of(d, &EntityKind::Insert(probe(Vec2::ZERO)));
    if bb.is_empty() || !(bb.width() > 1e-9 && bb.height() > 1e-9) {
        return Err(bad("superhatch", "the block has no size"));
    }
    let gap = point_param(p, "spacing").unwrap_or(Vec2::new(bb.width(), bb.height()));
    if !(gap.x > 1e-9 && gap.y > 1e-9) {
        return Err(bad("superhatch", "`spacing` must be positive"));
    }
    let area = Bounds2::from_points(poly.iter().copied());
    let (nx, ny) = (((area.width() / gap.x).ceil() as usize) + 1, ((area.height() / gap.y).ceil() as usize) + 1);
    if nx.saturating_mul(ny) > 20_000 {
        return Err(bad("superhatch", format!("that would make {} references; use a larger scale or spacing", nx.saturating_mul(ny))));
    }
    let clip = bool_or(p, "clip", true);
    let inside = |q: Vec2| cadcraft_geom::point_in_polygon(&poly, q);
    let mut make = Vec::new();
    for j in 0..ny {
        for i in 0..nx {
            let at = area.min - bb.min + Vec2::new(i as f64 * gap.x, j as f64 * gap.y);
            let cell = Bounds2::new(bb.min + at, bb.max + at);
            let cs = [cell.min, Vec2::new(cell.max.x, cell.min.y), cell.max, Vec2::new(cell.min.x, cell.max.y)];
            let n_in = cs.iter().filter(|c| inside(**c)).count();
            let vertex_in = poly.iter().any(|v| cell.contains(*v));
            let mut ins = probe(at);
            if n_in == 4 && !vertex_in {
                make.push(ins);
            } else if clip && (n_in > 0 || vertex_in || inside(cell.center())) {
                // The boundary in the block's own coordinates.
                let pts: Vec<Vec2> = poly.iter().map(|w| base + (*w - at).rotate_about(Vec2::ZERO, -rot) * (1.0 / scale)).collect();
                ins.clip = Some(ClipBoundary { points: pts, enabled: true, inverted: false });
                make.push(ins);
            }
        }
    }
    let mut made = Vec::new();
    for ins in make {
        made.push(s.add_entity(EntityKind::Insert(ins))?);
    }
    s.set_selection(made.clone());
    Ok(json!({ "handles": hexes(&made), "message": format!("{} references of {name} placed", made.len()) }))
}

// ---------------- DIMCENTER, DIMUPDATE ----------------

fn run_dimcenter(s: &mut Session, p: &Value) -> Result<Value> {
    let d = s.doc()?;
    let hs = super::only(d, &picked("dimcenter", s, p)?, |k| matches!(k, EntityKind::Circle(_) | EntityKind::Arc(_)));
    if hs.is_empty() {
        return Err(bad("dimcenter", "select circles or arcs"));
    }
    let style = d.header.str("DIMSTYLE", "Standard");
    let dimcen = d.header.get("DIMCEN").and_then(HVal::as_f64).or_else(|| d.dim_style(&style).map(|st| st.center_mark)).unwrap_or(2.5);
    let size = p.get("size").and_then(Value::as_f64).filter(|v| v.is_finite()).unwrap_or_else(|| dimcen * d.header.f64("DIMSCALE", 1.0).max(1e-9));
    if size == 0.0 {
        return Err(bad("dimcenter", "the center mark size (DIMCEN) is 0"));
    }
    let m = size.abs();
    let mut lines = Vec::new();
    for h in &hs {
        let (c, r) = match d.entity(*h).map(|e| &e.kind) {
            Some(EntityKind::Circle(ci)) => (ci.center.xy(), ci.radius),
            Some(EntityKind::Arc(a)) => (a.center.xy(), a.radius),
            _ => continue,
        };
        for k in 0..2 {
            let u = Vec2::from_angle(k as f64 * TAU / 4.0);
            lines.push(line(c - u * m, c + u * m));
            if size < 0.0 && r + m > 2.0 * m {
                lines.push(line(c + u * (2.0 * m), c + u * (r + m)));
                lines.push(line(c - u * (2.0 * m), c - u * (r + m)));
            }
        }
    }
    let mut made = Vec::new();
    for l in lines {
        made.push(s.add_entity(l)?);
    }
    Ok(json!({ "handles": hexes(&made), "message": format!("{} center marks", hs.len()) }))
}

fn run_dimupdate(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = picked("dimupdate", s, p)?;
    let run = crate::cmd::find_command("-dimstyle").map(|c| c.run).ok_or_else(|| bad("dimupdate", "-DIMSTYLE is not available"))?;
    let r = run(s, &json!({ "option": "apply", "handles": hexes(&hs) }))?;
    let n = r.get("changed").and_then(Value::as_u64).unwrap_or(0);
    Ok(json!({ "changed": n, "message": format!("{n} dimensions updated") }))
}

// ---------------- PLAN ----------------

fn run_plan(s: &mut Session, p: &Value) -> Result<Value> {
    if str_param(p, "ucs").is_some_and(|u| u.eq_ignore_ascii_case("world")) {
        let ucs = crate::cmd::find_command("ucs").map(|c| c.run).ok_or_else(|| bad("plan", "UCS is not available"))?;
        ucs(s, &json!({ "option": "world" }))?;
    }
    s.zoom_extents()?;
    Ok(json!({ "message": "Plan view" }))
}

// ---------------- ETRANSMIT ----------------

fn run_etransmit(s: &mut Session, _p: &Value) -> Result<Value> {
    let st = s.state()?;
    let folder = st.path.as_deref().and_then(|p| std::path::Path::new(p).parent()).map(std::path::Path::to_path_buf);
    let resolve = |raw: &str| {
        let pth = std::path::Path::new(raw);
        let full = if pth.is_absolute() { pth.to_path_buf() } else { folder.clone().unwrap_or_default().join(pth) };
        // Under the automation roots a path outside them is not even looked at.
        let found = crate::file_access::check_read(&full).is_ok() && full.is_file();
        (full.to_string_lossy().into_owned(), found)
    };
    let d: &Drawing = &st.doc;
    let mut files: Vec<Value> = Vec::new();
    for b in d.blocks.values() {
        if let Some(x) = &b.xref_path {
            let (path, found) = resolve(x);
            files.push(json!({ "kind": "xref", "name": b.name, "path": path, "found": found }));
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    let stores = std::iter::once(&d.model).chain(d.layouts.iter().map(|l| &l.entities));
    for e in stores.flat_map(|st| st.iter()) {
        if let EntityKind::Image(im) = &e.kind
            && !im.path.is_empty()
            && seen.insert(im.path.clone())
        {
            let (path, found) = resolve(&im.path);
            files.push(json!({ "kind": "image", "name": im.path, "path": path, "found": found }));
        }
    }
    let missing = files.iter().filter(|f| f["found"] == json!(false)).count();
    Ok(json!({ "files": files, "missing": missing, "message": format!("{} files referenced ({missing} not found)", files.len()) }))
}
