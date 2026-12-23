//! Layer tools: COPYTOLAYER, LAYTRANS, LAYWALK and SETBYLAYER.

use std::collections::BTreeSet;
use std::sync::Arc;

use cadcraft_color::Color;
use cadcraft_doc::{Common, Drawing, EntityKind, Lineweight, Transparency};
use cadcraft_geom::{Mat3, Vec2};
use serde_json::{Value, json};

use super::super::{CommandSpec, bad, bool_or, point_param, str_param};
use super::{Ask, Q, SelectAsk, ask, hexes, keyword, picked, wild};
use crate::{Accept, Input, Interactive, Prompt, Result, Session, Step};

const COPYTOLAYER_ASK: &[Ask] = &[ask("layer", "Destination layer name", Q::Text, ""), ask("offset", "Displacement <none>", Q::Point, "")];
const SETBYLAYER_ASK: &[Ask] = &[ask("blocks", "Include blocks?", Q::Kw(&["Yes", "No"]), "Yes")];

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("copytolayer", "Copy Objects to New Layer", run_copytolayer)
            .menu(&["Format", "Layer Tools", "Copy Objects to New Layer"])
            .params("{handles?, layer, offset?: [dx,dy], create?: true (make the layer when it doesn't exist)}")
            .interactive(|_| SelectAsk::boxed("COPYTOLAYER", run_copytolayer, true, COPYTOLAYER_ASK)),
        CommandSpec::new("laytrans", "Layer Translator...", run_laytrans)
            .menu(&["Tools", "CAD Standards", "Layer Translator..."])
            .params("{map: {\"old layer\": \"new layer\", ...} | [[old, new], ...]} (the old layers' objects move to the new ones, created as needed, and the old layers go; wildcards in old names)"),
        CommandSpec::new("laywalk", "Layer Walk", run_laywalk)
            .menu(&["Format", "Layer Tools", "Layer Walk"])
            .params("{layer?} (shows only that layer and keeps it so; without: lists the layers and how many objects each holds)")
            .interactive(|s| Ok(Box::new(LayWalkM::new(s)))),
        CommandSpec::new("setbylayer", "Set to ByLayer", run_setbylayer)
            .menu(&["Modify", "Change to ByLayer"])
            .params("{handles?, color?: true, linetype?: true, lineweight?: true, transparency?: true, blocks?: false (also the objects in the blocks referenced)}")
            .interactive(|_| SelectAsk::boxed("SETBYLAYER", run_setbylayer, true, SETBYLAYER_ASK)),
    ]
}

fn run_copytolayer(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = picked("copytolayer", s, p)?;
    let name = str_param(p, "layer").map(str::trim).filter(|n| !n.is_empty()).ok_or_else(|| bad("copytolayer", "`layer` is required"))?.to_string();
    let layer = match s.doc()?.layer(&name) {
        Some(l) => l.name.clone(),
        None if bool_or(p, "create", true) => {
            if !crate::cmd::layer::valid_name(&name) {
                return Err(bad("copytolayer", format!("`{name}` is not a valid layer name")));
            }
            s.doc_mut()?.ensure_layer(&name);
            name
        }
        None => return Err(bad("copytolayer", format!("no layer `{name}`"))),
    };
    let off = point_param(p, "offset").unwrap_or(Vec2::ZERO);
    let made = crate::cmd::modify::transform_entities(s, &hs, &Mat3::translate(off), true)?;
    let d = s.doc_mut()?;
    for h in &made {
        d.modify_entity(*h, |e| e.common.layer.clone_from(&layer))?;
    }
    s.set_selection(made.clone());
    Ok(json!({ "handles": hexes(&made), "message": format!("{} objects copied to layer {layer}", made.len()) }))
}

fn run_laytrans(s: &mut Session, p: &Value) -> Result<Value> {
    let pairs: Vec<(String, String)> = match p.get("map") {
        Some(Value::Object(m)) => m.iter().filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_string()))).collect(),
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|r| {
                let r = r.as_array()?;
                Some((r.first()?.as_str()?.to_string(), r.get(1)?.as_str()?.to_string()))
            })
            .collect(),
        _ => return Err(bad("laytrans", "`map` is required: {\"old\": \"new\", ...}")),
    };
    if pairs.is_empty() {
        return Err(bad("laytrans", "`map` names no layers"));
    }
    let merge = crate::cmd::find_command("laymrg").map(|c| c.run).ok_or_else(|| bad("laytrans", "LAYMRG is not available"))?;
    let mut moved = Vec::new();
    for (from, to) in pairs {
        let to = to.trim().to_string();
        if !crate::cmd::layer::valid_name(&to) {
            return Err(bad("laytrans", format!("`{to}` is not a valid layer name")));
        }
        let d = s.doc()?;
        let froms: Vec<String> = d.layers.iter().map(|l| l.name.clone()).filter(|n| wild(from.trim(), n) && !n.eq_ignore_ascii_case(&to)).collect();
        if froms.is_empty() {
            continue;
        }
        s.doc_mut()?.ensure_layer(&to);
        merge(s, &json!({ "from": froms, "to": to }))?;
        moved.push(json!({ "from": froms, "to": to }));
    }
    let n = moved.len();
    Ok(json!({ "translated": moved, "message": format!("{n} layer translations done") }))
}

/// How many objects of the current space are on each layer.
fn layer_counts(s: &Session) -> Result<Vec<(String, usize)>> {
    let d = s.doc()?;
    let space = s.space();
    let st = d.space(&space);
    Ok(d.layers
        .iter()
        .map(|l| (l.name.clone(), st.map_or(0, |st| st.iter().filter(|e| e.common.layer.eq_ignore_ascii_case(&l.name)).count())))
        .collect())
}

/// Show only `name`: every other layer off, that one on and thawed.
fn show_only(d: &mut Drawing, name: &str) {
    for l in d.layers.iter_mut() {
        let me = l.name.eq_ignore_ascii_case(name);
        l.on = me;
        if me {
            l.frozen = false;
        }
    }
}

fn run_laywalk(s: &mut Session, p: &Value) -> Result<Value> {
    if let Some(name) = str_param(p, "layer") {
        let name = s.doc()?.layer(name).map(|l| l.name.clone()).ok_or_else(|| bad("laywalk", format!("no layer `{name}`")))?;
        show_only(s.doc_mut()?, &name);
        return Ok(json!({ "layer": name, "message": format!("Only layer {name} is shown") }));
    }
    let counts = layer_counts(s)?;
    let msg = counts.iter().map(|(n, c)| format!("{n}: {c}")).collect::<Vec<_>>().join("\n");
    Ok(json!({ "layers": counts.iter().map(|(n, c)| json!({ "name": n, "objects": c })).collect::<Vec<_>>(), "message": msg }))
}

/// LAYWALK at the command line: one layer at a time is shown; Enter goes on to the next.
/// Exit (or Esc) puts the layers back as they were, Keep leaves the layer shown.
struct LayWalkM {
    layers: Vec<(String, usize)>,
    i: usize,
    orig: Option<Arc<Drawing>>,
}

const WALK_KW: &[&str] = &["Next", "Previous", "Keep", "eXit"];

impl LayWalkM {
    fn new(s: &Session) -> Self {
        LayWalkM { layers: layer_counts(s).unwrap_or_default(), i: 0, orig: None }
    }
    fn show(&self, s: &mut Session) -> Result<()> {
        if let Some((name, _)) = self.layers.get(self.i) {
            show_only(s.doc_mut()?, name);
        }
        Ok(())
    }
    fn restore(&mut self, s: &mut Session) {
        if let Some(o) = self.orig.take()
            && let Ok(st) = s.state_mut()
        {
            st.restore_drawing(o);
            st.revision += 1;
        }
    }
    fn go(&mut self, s: &mut Session, step: isize) -> Result<Step> {
        let n = self.layers.len().max(1) as isize;
        self.i = (self.i as isize + step).rem_euclid(n) as usize;
        self.show(s)?;
        Ok(Step::Continue)
    }
}

impl Interactive for LayWalkM {
    fn name(&self) -> &'static str {
        "LAYWALK"
    }
    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        if self.layers.is_empty() {
            return Ok(Step::Cancel);
        }
        self.orig = Some(s.state()?.doc.clone());
        self.show(s)?;
        Ok(Step::Continue)
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        let (name, n) = self.layers.get(self.i).cloned().unwrap_or_default();
        Prompt::new(
            format!("Layer \"{name}\" ({n} objects, {}/{}) — layer name or", self.i + 1, self.layers.len()),
            Accept { point: false, number: false, text: true, select: false, enter: true },
        )
        .kw(WALK_KW)
        .default("Next")
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match i {
            Input::Enter => self.go(s, 1),
            Input::Cancel => {
                self.restore(s);
                Ok(Step::Cancel)
            }
            Input::Keyword(t) | Input::Text(t) => {
                if let Some(pos) = self.layers.iter().position(|(n, _)| n.eq_ignore_ascii_case(t.trim()) || (t.contains(['*', '?']) && wild(t.trim(), n))) {
                    self.i = pos;
                    self.show(s)?;
                    return Ok(Step::Continue);
                }
                match keyword(WALK_KW, &t) {
                    Some("Next") => self.go(s, 1),
                    Some("Previous") => self.go(s, -1),
                    Some("Keep") => {
                        self.orig = None;
                        Ok(Step::Done)
                    }
                    Some(_) => {
                        self.restore(s);
                        Ok(Step::Done)
                    }
                    None => {
                        s.echo(format!("No layer \"{}\".", t.trim()));
                        Ok(Step::Continue)
                    }
                }
            }
            _ => Ok(Step::Continue),
        }
    }
    fn cancelled(&mut self, s: &mut Session) {
        self.restore(s);
    }
}

fn run_setbylayer(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = picked("setbylayer", s, p)?;
    let (color, lt, lw, tr) =
        (bool_or(p, "color", true), bool_or(p, "linetype", true), bool_or(p, "lineweight", true), bool_or(p, "transparency", true));
    let blocks = match p.get("blocks") {
        Some(Value::String(v)) => v.to_ascii_lowercase().starts_with('y'),
        Some(v) => v.as_bool().unwrap_or(false),
        None => false,
    };
    let set = |c: &mut Common| {
        if color {
            c.color = Color::ByLayer;
        }
        if lt {
            c.linetype = "ByLayer".into();
        }
        if lw {
            c.lineweight = Lineweight::ByLayer;
        }
        if tr {
            c.transparency = Transparency::ByLayer;
        }
    };
    let d = s.doc()?;
    let mut names = BTreeSet::new();
    if blocks {
        let mut todo: Vec<String> =
            hs.iter().filter_map(|h| d.entity(*h)).filter_map(|e| if let EntityKind::Insert(i) = &e.kind { Some(i.block.clone()) } else { None }).collect();
        while let Some(n) = todo.pop() {
            let Some(b) = d.block(&n) else { continue };
            if b.xref_path.is_some() || !names.insert(b.name.clone()) {
                continue;
            }
            todo.extend(b.entities.iter().filter_map(|e| if let EntityKind::Insert(i) = &e.kind { Some(i.block.clone()) } else { None }));
        }
    }
    let d = s.doc_mut()?;
    for h in &hs {
        d.modify_entity(*h, |e| set(&mut e.common))?;
    }
    for n in &names {
        if let Some(b) = d.blocks.get_mut(n) {
            let b = Arc::make_mut(b);
            for h in b.entities.handles() {
                b.entities.modify(h, |e| set(&mut e.common));
            }
        }
    }
    let mut msg = format!("{} objects changed to ByLayer", hs.len());
    if !names.is_empty() {
        msg.push_str(&format!(", and the objects in {} blocks", names.len()));
    }
    Ok(json!({ "changed": hs.len(), "blocks": names.len(), "message": msg }))
}
