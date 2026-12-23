//! Attributes and blocks: ATTOUT, ATTIN, GATTE, BCOUNT and BSCALE.

use std::collections::BTreeMap;

use cadcraft_doc::{EntityKind, Handle};
use cadcraft_geom::Mat3;
use serde_json::{Value, json};

use super::super::{CommandSpec, bad, bool_or, size_param, str_param, targets};
use super::{Ask, Q, SelectAsk, ask, hexes, only, read_text, write_text};
use crate::{Result, Session};

const BSCALE_ASK: &[Ask] = &[ask("factor", "Scale factor", Q::Num, "1"), ask("mode", "Scale", Q::Kw(&["Relative", "Absolute"]), "Relative")];
const GATTE_ASK: &[Ask] = &[ask("tag", "Attribute tag", Q::Text, ""), ask("value", "New value", Q::Text, "")];

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("attout", "Export Attributes...", run_attout)
            .menu(&["Express", "Blocks", "Export Attribute Information..."])
            .params("{path? (a tab-separated .txt; else only returned as `text`), handles? (default: every block reference with attributes in the current space)}")
            .noundo(),
        CommandSpec::new("attin", "Import Attributes...", run_attin)
            .menu(&["Express", "Blocks", "Import Attribute Information..."])
            .params("{path | text} (the tab-separated table ATTOUT writes: HANDLE, BLOCKNAME, then a column per tag; <> leaves a value as it is)"),
        CommandSpec::new("gatte", "Global Attribute Edit", run_gatte)
            .menu(&["Express", "Blocks", "Global Attribute Edit"])
            .params("{block (or `handle` of one of its references), tag, value} (every reference to the block in every space)")
            .interactive(|_| SelectAsk::boxed("GATTE", run_gatte, true, GATTE_ASK)),
        CommandSpec::new("bcount", "Count Blocks", run_bcount)
            .menu(&["Express", "Blocks", "Count Blocks"])
            .params("{handles?} (default: the whole current space)")
            .noundo()
            .interactive(|_| SelectAsk::boxed("BCOUNT", run_bcount, false, &[])),
        CommandSpec::new("bscale", "Scale Block References", run_bscale)
            .menu(&["Express", "Blocks", "Scale Block References"])
            .params("{handles?, factor, mode?: relative|absolute} (each reference scales about its insertion point)")
            .interactive(|_| SelectAsk::boxed("BSCALE", run_bscale, true, BSCALE_ASK)),
    ]
}

fn clean(v: &str) -> String {
    v.replace(['\t', '\r', '\n'], " ")
}

fn run_attout(s: &mut Session, p: &Value) -> Result<Value> {
    let d = s.doc()?;
    let given = targets(s, p)?;
    let hs: Vec<Handle> = if given.is_empty() {
        let space = s.space();
        d.space(&space).into_iter().flat_map(|st| st.iter()).map(|e| e.handle).collect()
    } else {
        given
    };
    let refs: Vec<(Handle, String, Vec<(String, String)>)> = hs
        .iter()
        .filter_map(|h| match d.entity(*h).map(|e| &e.kind) {
            Some(EntityKind::Insert(i)) if !i.attribs.is_empty() => {
                Some((*h, i.block.clone(), i.attribs.iter().map(|a| (a.tag.clone(), a.text.value.clone())).collect()))
            }
            _ => None,
        })
        .collect();
    if refs.is_empty() {
        return Err(bad("attout", "no block references with attributes"));
    }
    let mut tags: Vec<String> = Vec::new();
    for (_, _, atts) in &refs {
        for (t, _) in atts {
            if !tags.iter().any(|x| x.eq_ignore_ascii_case(t)) {
                tags.push(t.clone());
            }
        }
    }
    let mut out = format!("HANDLE\tBLOCKNAME\t{}\r\n", tags.iter().map(|t| clean(t)).collect::<Vec<_>>().join("\t"));
    for (h, block, atts) in &refs {
        let vals: Vec<String> =
            tags.iter().map(|t| atts.iter().find(|(x, _)| x.eq_ignore_ascii_case(t)).map_or_else(|| "<>".to_string(), |(_, v)| clean(v))).collect();
        out.push_str(&format!("'{}\t{}\t{}\r\n", h.hex(), clean(block), vals.join("\t")));
    }
    let path = str_param(p, "path").filter(|p| !p.trim().is_empty());
    if let Some(path) = path {
        write_text("attout", path, &out)?;
    }
    let msg = match path {
        Some(path) => format!("{} block references written to {path}", refs.len()),
        None => format!("{} block references exported", refs.len()),
    };
    Ok(json!({ "count": refs.len(), "tags": tags, "text": out, "path": path, "message": msg }))
}

fn run_attin(s: &mut Session, p: &Value) -> Result<Value> {
    let text = match str_param(p, "text") {
        Some(t) => t.to_string(),
        None => read_text("attin", str_param(p, "path").ok_or_else(|| bad("attin", "`path` or `text` is required"))?)?,
    };
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let head: Vec<String> = lines.next().unwrap_or("").split('\t').map(|c| c.trim().to_string()).collect();
    if head.len() < 3 || !head.first().is_some_and(|c| c.eq_ignore_ascii_case("handle")) {
        return Err(bad("attin", "the first line must be HANDLE, BLOCKNAME and the attribute tags, separated by tabs"));
    }
    let tags: Vec<String> = head.iter().skip(2).cloned().collect();
    let mut rows: Vec<(Handle, Vec<(String, String)>)> = Vec::new();
    let mut unknown = 0;
    for l in lines {
        let f: Vec<&str> = l.split('\t').collect();
        let Some(h) = f.first().and_then(|c| Handle::parse_hex(c.trim().trim_start_matches('\''))) else {
            unknown += 1;
            continue;
        };
        let vals = tags.iter().enumerate().filter_map(|(i, t)| f.get(i + 2).filter(|v| v.trim() != "<>").map(|v| (t.clone(), v.trim_end_matches('\r').to_string())));
        rows.push((h, vals.collect()));
    }
    let d = s.doc_mut()?;
    let mut changed = 0usize;
    for (h, vals) in rows {
        if !matches!(d.entity(h).map(|e| &e.kind), Some(EntityKind::Insert(_))) {
            unknown += 1;
            continue;
        }
        d.modify_entity(h, |e| {
            if let EntityKind::Insert(i) = &mut e.kind {
                for a in &mut i.attribs {
                    if let Some((_, v)) = vals.iter().find(|(t, _)| t.eq_ignore_ascii_case(&a.tag))
                        && a.text.value != *v
                    {
                        a.text.value.clone_from(v);
                        changed += 1;
                    }
                }
            }
        })?;
    }
    let mut msg = format!("{changed} attribute values changed");
    if unknown > 0 {
        msg.push_str(&format!(" ({unknown} rows name no block reference in this drawing)"));
    }
    Ok(json!({ "changed": changed, "skipped": unknown, "message": msg }))
}

/// Every block reference in model space and the layouts.
fn all_inserts(d: &cadcraft_doc::Drawing) -> Vec<(Handle, String)> {
    let stores = std::iter::once(&d.model).chain(d.layouts.iter().map(|l| &l.entities));
    stores
        .flat_map(|st| st.iter())
        .filter_map(|e| match &e.kind {
            EntityKind::Insert(i) => Some((e.handle, i.block.clone())),
            _ => None,
        })
        .collect()
}

fn run_gatte(s: &mut Session, p: &Value) -> Result<Value> {
    let d = s.doc()?;
    let block = match str_param(p, "block") {
        Some(b) => b.to_string(),
        None => targets(s, p)?
            .iter()
            .find_map(|h| match d.entity(*h).map(|e| &e.kind) {
                Some(EntityKind::Insert(i)) => Some(i.block.clone()),
                _ => None,
            })
            .ok_or_else(|| bad("gatte", "`block` or a block reference is required"))?,
    };
    let tag = str_param(p, "tag").map(str::trim).filter(|t| !t.is_empty()).ok_or_else(|| bad("gatte", "`tag` is required"))?.to_string();
    let value = str_param(p, "value").unwrap_or("").to_string();
    let refs: Vec<Handle> = all_inserts(d).into_iter().filter(|(_, b)| b.eq_ignore_ascii_case(&block)).map(|(h, _)| h).collect();
    let d = s.doc_mut()?;
    let mut changed = 0usize;
    for h in &refs {
        d.modify_entity(*h, |e| {
            if let EntityKind::Insert(i) = &mut e.kind {
                for a in i.attribs.iter_mut().filter(|a| a.tag.eq_ignore_ascii_case(&tag)) {
                    a.text.value.clone_from(&value);
                    changed += 1;
                }
            }
        })?;
    }
    Ok(json!({ "references": refs.len(), "changed": changed, "message": format!("{changed} attributes of {} references to {block} changed", refs.len()) }))
}

fn run_bcount(s: &mut Session, p: &Value) -> Result<Value> {
    let d = s.doc()?;
    let given = targets(s, p)?;
    let hs: Vec<Handle> = if given.is_empty() {
        let space = s.space();
        d.space(&space).into_iter().flat_map(|st| st.iter()).map(|e| e.handle).collect()
    } else {
        given
    };
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for h in hs {
        if let Some(EntityKind::Insert(i)) = d.entity(h).map(|e| &e.kind) {
            *counts.entry(i.block.clone()).or_default() += (i.cols.max(1) * i.rows.max(1)) as usize;
        }
    }
    let width = counts.keys().map(|k| k.chars().count()).max().unwrap_or(5).max(5);
    let mut msg = format!("{:<width$}  Count\n{}", "Block", "-".repeat(width + 7));
    for (k, n) in &counts {
        msg.push_str(&format!("\n{k:<width$}  {n}"));
    }
    if counts.is_empty() {
        msg = "No block references.".into();
    }
    Ok(json!({ "counts": counts, "message": msg }))
}

fn run_bscale(s: &mut Session, p: &Value) -> Result<Value> {
    let f = size_param("bscale", p, "factor", false)?.ok_or_else(|| bad("bscale", "`factor` is required"))?;
    let absolute = str_param(p, "mode").is_some_and(|m| m.eq_ignore_ascii_case("absolute")) || bool_or(p, "absolute", false);
    let d = s.doc()?;
    let hs = only(d, &targets(s, p)?, |k| matches!(k, EntityKind::Insert(_)));
    if hs.is_empty() {
        return Err(bad("bscale", "select block references first"));
    }
    let mut moves = Vec::new();
    for h in &hs {
        if let Some(EntityKind::Insert(i)) = d.entity(*h).map(|e| &e.kind) {
            let cur = i.scale.x.abs();
            let k = if absolute && cur > 1e-12 { f / cur } else { f };
            moves.push((*h, Mat3::scale_about(i.insert.xy(), k)));
        }
    }
    for (h, m) in &moves {
        crate::cmd::modify::transform_entities(s, &[*h], m, false)?;
    }
    Ok(json!({ "handles": hexes(&hs), "message": format!("{} block references scaled", moves.len()) }))
}
