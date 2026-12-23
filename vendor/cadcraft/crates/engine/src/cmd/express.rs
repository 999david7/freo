//! AutoCAD's Express Tools and the other 2D commands CADCraft had no counterpart for: text tools
//! (TCASE, TCOUNT, TORIENT, SCALETEXT, JUSTIFYTEXT, TEXTALIGN, TEXTMASK, TCIRCLE, ARCTEXT,
//! TXTEXP), attribute exchange (ATTOUT, ATTIN, GATTE), block tools (BCOUNT, BSCALE), layer tools
//! (COPYTOLAYER, LAYTRANS, LAYWALK, SETBYLAYER), FIELD and UPDATEFIELD, HYPERLINK, FILTER, GCEN,
//! SUPERHATCH, DIMCENTER, DIMUPDATE, PLAN and ETRANSMIT.

mod attrs;
mod layers;
mod misc;
mod text;

use cadcraft_doc::{Drawing, Entity, EntityKind, Handle};
use cadcraft_geom::{Bounds2, Vec2};
use serde_json::{Map, Value, json};

use super::machines::{SelOutcome, SelectPhase};
use super::{CommandSpec, Run, bad, targets};
use crate::{Accept, Input, Interactive, Prompt, Result, Session, Step};

pub fn specs() -> Vec<CommandSpec> {
    let mut v = Vec::new();
    v.extend(text::specs());
    v.extend(attrs::specs());
    v.extend(layers::specs());
    v.extend(misc::specs());
    v
}

// ---------------- a select-then-ask command ----------------

/// What one question of a [`SelectAsk`] takes.
#[derive(Clone, Copy)]
pub(super) enum Q {
    /// One of these keywords; the parameter is the keyword in lower case.
    Kw(&'static [&'static str]),
    Num,
    Text,
    Point,
    /// A 3D point: a click (at the Z of the snapped or typed point) or typed `x,y,z`.
    P3,
    /// A distance: a number, or a point whose distance from the point parameter named here is
    /// taken.
    Dist(&'static str),
    /// A 3D point or one of these keywords (stored in lower case).
    P3Kw(&'static [&'static str]),
    /// 3D points until Enter (an array, possibly empty).
    Multi3,
    /// One object (its handle).
    Pick,
    /// A number or one of these keywords (stored in lower case).
    NumKw(&'static [&'static str]),
}

/// One question: the parameter it fills, its prompt, what it takes and the answer Enter gives
/// (empty: Enter leaves the parameter out).
#[derive(Clone, Copy)]
pub(super) struct Ask {
    pub key: &'static str,
    pub msg: &'static str,
    pub q: Q,
    pub default: &'static str,
    /// `key=value` (or `key!=value`): asked only when the answer to `key` is (is not) `value`.
    pub when: &'static str,
}

pub(super) const fn ask(key: &'static str, msg: &'static str, q: Q, default: &'static str) -> Ask {
    Ask { key, msg, q, default, when: "" }
}

/// [`ask`], asked only when `when` (`key=value` or `key!=value`) holds.
pub(super) const fn ask_if(when: &'static str, key: &'static str, msg: &'static str, q: Q, default: &'static str) -> Ask {
    Ask { key, msg, q, default, when }
}

/// The command line form of a parameter command: objects are selected (the pickfirst selection
/// counts), the questions are asked in turn and the command's own `run` does the work with the
/// answers, as `execute` would with the same parameters.
pub(super) struct SelectAsk {
    name: &'static str,
    run: Run,
    select: bool,
    asks: &'static [Ask],
    sel: SelectPhase,
    objs: Vec<Handle>,
    i: usize,
    params: Map<String, Value>,
    /// the points of a [`Q::Multi3`] question so far
    multi: Vec<Value>,
    /// the picking of a [`Q::Pick`] question
    pick: Option<SelectPhase>,
    /// the prompt text in front of the first selection (default "Select objects")
    sel_msg: &'static str,
}

impl SelectAsk {
    pub(super) fn boxed(name: &'static str, run: Run, select: bool, asks: &'static [Ask]) -> Result<Box<dyn Interactive>> {
        Self::boxed_msg(name, run, select, "", asks)
    }

    /// [`SelectAsk::boxed`] with its own selection prompt ("Select objects to extrude").
    pub(super) fn boxed_msg(name: &'static str, run: Run, select: bool, sel_msg: &'static str, asks: &'static [Ask]) -> Result<Box<dyn Interactive>> {
        let mut m = SelectAsk { name, run, select, asks, sel: SelectPhase::default(), objs: Vec::new(), i: 0, params: Map::new(), multi: Vec::new(), pick: None, sel_msg };
        m.i = m.first_from(0);
        Ok(Box::new(m))
    }

    /// Whether question `a` is asked with the answers so far.
    fn applies(&self, a: &Ask) -> bool {
        if a.when.is_empty() {
            return true;
        }
        let (key, val, neg) = match a.when.split_once("!=") {
            Some((k, v)) => (k, v, true),
            None => match a.when.split_once('=') {
                Some((k, v)) => (k, v, false),
                None => return true,
            },
        };
        let have = self.params.get(key).and_then(Value::as_str).unwrap_or("");
        (have == val) != neg
    }

    /// The first question from `i` on that applies.
    fn first_from(&self, mut i: usize) -> usize {
        while let Some(a) = self.asks.get(i) {
            if self.applies(a) {
                break;
            }
            i += 1;
        }
        i
    }

    /// The point parameter `key` as a 3D point.
    fn point3_param(&self, key: &str) -> Option<cadcraft_geom::Vec3> {
        let a = self.params.get(key)?.as_array()?;
        Some(cadcraft_geom::Vec3::new(a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2).and_then(Value::as_f64).unwrap_or(0.0)))
    }

    /// A typed 3D point.
    fn typed3(s: &Session, t: &str) -> Option<Value> {
        let p = s.parse_typed_point3(t, s.last_point3())?;
        Some(json!([p.x, p.y, p.z]))
    }

    fn finish(&mut self, s: &mut Session) -> Result<Step> {
        if self.select {
            self.params.insert("handles".into(), json!(hexes(&self.objs)));
        }
        let r = (self.run)(s, &Value::Object(self.params.clone()))?;
        if let Some(m) = r.get("message").and_then(Value::as_str) {
            s.echo(m.to_string());
        }
        Ok(Step::Done)
    }

    fn next(&mut self, s: &mut Session) -> Result<Step> {
        self.i = self.first_from(self.i + 1);
        self.multi.clear();
        self.pick = None;
        if self.i >= self.asks.len() { self.finish(s) } else { Ok(Step::Continue) }
    }

    /// After the selection: the questions, or the run when there are none left.
    fn after_selection(&mut self, s: &mut Session) -> Result<Step> {
        if self.i >= self.asks.len() { self.finish(s) } else { Ok(Step::Continue) }
    }

    fn answer(&mut self, s: &mut Session, v: Value) -> Result<Step> {
        if let Some(a) = self.asks.get(self.i) {
            self.params.insert(a.key.into(), v);
        }
        self.next(s)
    }

    /// The parameter value of typed or default text for question `a`; `None` when it doesn't fit.
    fn value_of(a: &Ask, t: &str) -> Option<Value> {
        let t = t.trim();
        match a.q {
            Q::Kw(kws) => keyword(kws, t).map(|k| Value::String(k.to_ascii_lowercase())),
            Q::Num => number(t).map(|n| json!(n)),
            Q::Text => Some(Value::String(t.to_string())),
            Q::Point => super::point_value(&Value::String(t.to_string())).map(|p| json!([p.x, p.y])),
            // the session forms (typed 3D points, distances from points) are read in `input`
            Q::P3 | Q::Multi3 => {
                let n: Vec<f64> = t.split(',').map(number).collect::<Option<Vec<f64>>>()?;
                (n.len() == 2 || n.len() == 3).then(|| json!([n[0], n[1], n.get(2).copied().unwrap_or(0.0)]))
            }
            Q::Dist(_) => number(t).map(|n| json!(n)),
            Q::P3Kw(kws) => keyword(kws, t).map(|k| Value::String(k.to_ascii_lowercase())).or_else(|| Self::value_of(&Ask { q: Q::P3, ..*a }, t)),
            Q::Pick => None,
            Q::NumKw(kws) => number(t).map(|n| json!(n)).or_else(|| keyword(kws, t).map(|k| Value::String(k.to_ascii_lowercase()))),
        }
    }
}

/// A typed answer as a keyword of `kws`: the whole keyword, its capital letters (AutoCAD's
/// short form) or the start of it, in any case.
pub(super) fn keyword(kws: &[&'static str], t: &str) -> Option<&'static str> {
    let l = t.trim().to_ascii_lowercase();
    if l.is_empty() {
        return None;
    }
    let short = |k: &str| k.chars().filter(char::is_ascii_uppercase).collect::<String>().to_ascii_lowercase();
    kws.iter()
        .find(|k| k.eq_ignore_ascii_case(&l))
        .or_else(|| kws.iter().find(|k| short(k) == l))
        .or_else(|| kws.iter().find(|k| k.to_ascii_lowercase().starts_with(&l)))
        .copied()
}

/// A number typed with a decimal point or a decimal comma.
pub(super) fn number(t: &str) -> Option<f64> {
    let t = t.trim();
    t.parse::<f64>().ok().or_else(|| t.replace(',', ".").parse::<f64>().ok()).filter(|v| v.is_finite())
}

impl Interactive for SelectAsk {
    fn name(&self) -> &'static str {
        self.name
    }
    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        if self.select {
            self.sel = SelectPhase::begin(s);
            if !self.sel.done {
                return Ok(Step::Continue);
            }
            self.objs = self.sel.picked.clone();
        }
        self.after_selection(s)
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        if self.select && !self.sel.done {
            let p = self.sel.prompt();
            return if self.sel_msg.is_empty() || self.sel.removing { p } else { Prompt::new(self.sel_msg, Accept::SELECT) };
        }
        let Some(a) = self.asks.get(self.i) else { return Prompt::new("", Accept::TEXT) };
        let pt_text = Accept { point: true, number: false, text: true, select: false, enter: true };
        let p = match a.q {
            Q::Kw(k) => Prompt::new(a.msg, Accept { point: false, number: false, text: true, select: false, enter: true }).kw(k),
            Q::Num => Prompt::new(a.msg, Accept::NUMBER),
            Q::Text => Prompt::new(a.msg, Accept::TEXT),
            Q::Point => Prompt::new(a.msg, Accept::POINT),
            Q::P3 | Q::Multi3 => Prompt::new(a.msg, pt_text),
            Q::Dist(_) => Prompt::new(a.msg, Accept::POINT_OR_NUMBER),
            Q::P3Kw(k) => Prompt::new(a.msg, pt_text).kw(k),
            Q::Pick => Prompt::new(a.msg, Accept::SELECT),
            Q::NumKw(k) => Prompt::new(a.msg, Accept { point: false, number: true, text: true, select: false, enter: true }).kw(k),
        };
        if a.default.is_empty() { p } else { p.default(a.default) }
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if self.select && !self.sel.done {
            return match self.sel.feed(s, &i)? {
                SelOutcome::More => Ok(Step::Continue),
                SelOutcome::Empty => Ok(Step::Cancel),
                SelOutcome::Done(hs) => {
                    self.objs = hs;
                    self.after_selection(s)
                }
            };
        }
        let Some(a) = self.asks.get(self.i).copied() else { return Ok(Step::Cancel) };
        if matches!(i, Input::Cancel) {
            return Ok(Step::Cancel);
        }
        match a.q {
            Q::Pick => {
                let ph = self.pick.get_or_insert_with(SelectPhase::single);
                return match ph.feed(s, &i)? {
                    SelOutcome::More => Ok(Step::Continue),
                    SelOutcome::Empty => Ok(Step::Cancel),
                    SelOutcome::Done(hs) => match hs.first() {
                        Some(h) => self.answer(s, json!(h.hex())),
                        None => Ok(Step::Cancel),
                    },
                };
            }
            Q::P3 | Q::P3Kw(_) | Q::Dist(_) | Q::Multi3 => {
                let here = match &i {
                    Input::Point(p) => Some(json!([p.x, p.y, s.point_z()])),
                    Input::Text(t) if matches!(a.q, Q::P3 | Q::P3Kw(_) | Q::Multi3) || number(t).is_none() => Self::typed3(s, t),
                    _ => None,
                };
                if let Some(pt) = here {
                    return match a.q {
                        Q::Multi3 => {
                            self.multi.push(pt);
                            Ok(Step::Continue)
                        }
                        Q::Dist(from) => match self.point3_param(from) {
                            Some(b) => {
                                let q = cadcraft_geom::Vec3::new(pt[0].as_f64().unwrap_or(0.0), pt[1].as_f64().unwrap_or(0.0), pt[2].as_f64().unwrap_or(0.0));
                                self.answer(s, json!((q - b).len()))
                            }
                            None => Ok(Step::Continue),
                        },
                        _ => self.answer(s, pt),
                    };
                }
                if matches!(a.q, Q::Multi3) && matches!(i, Input::Enter) {
                    let pts = Value::Array(std::mem::take(&mut self.multi));
                    return self.answer(s, pts);
                }
            }
            _ => {}
        }
        match i {
            Input::Cancel => Ok(Step::Cancel),
            Input::Enter if a.default.is_empty() => self.next(s),
            Input::Enter => match Self::value_of(&a, a.default) {
                Some(v) => self.answer(s, v),
                None => self.next(s),
            },
            Input::Point(p) if matches!(a.q, Q::Point) => self.answer(s, json!([p.x, p.y])),
            Input::Keyword(t) | Input::Text(t) => match Self::value_of(&a, &t) {
                Some(v) => self.answer(s, v),
                None => {
                    s.echo(match a.q {
                        Q::Kw(k) => format!("Enter one of: {}", k.join(", ")),
                        Q::Num | Q::Dist(_) => "Requires a number.".to_string(),
                        Q::NumKw(k) => format!("Enter a number or one of: {}", k.join(", ")),
                        _ => "Invalid input.".to_string(),
                    });
                    Ok(Step::Continue)
                }
            },
            _ => Ok(Step::Continue),
        }
    }
}

// ---------------- shared helpers ----------------

pub(super) fn hexes(hs: &[Handle]) -> Vec<String> {
    hs.iter().map(|h| h.hex()).collect()
}

/// The objects a command works on: `handles`/`handle`, else the selection. None is an error
/// naming the command.
pub(super) fn picked(cmd: &str, s: &Session, p: &Value) -> Result<Vec<Handle>> {
    let hs = targets(s, p)?;
    if hs.is_empty() {
        return Err(bad(cmd, "select objects first (or pass `handles`)"));
    }
    Ok(hs)
}

/// The objects among `hs` that `keep` accepts.
pub(super) fn only(d: &Drawing, hs: &[Handle], keep: impl Fn(&EntityKind) -> bool) -> Vec<Handle> {
    hs.iter().copied().filter(|h| d.entity(*h).is_some_and(|e| keep(&e.kind))).collect()
}

pub(super) fn is_text(k: &EntityKind) -> bool {
    matches!(k, EntityKind::Text(_) | EntityKind::MText(_) | EntityKind::AttDef(_))
}

/// Text objects among the targets; none is an error.
pub(super) fn texts(cmd: &str, s: &Session, p: &Value) -> Result<Vec<Handle>> {
    let hs = only(s.doc()?, &targets(s, p)?, is_text);
    if hs.is_empty() {
        return Err(bad(cmd, "select text, multiline text or attribute definitions first"));
    }
    Ok(hs)
}

/// A text object's rotation (radians), the point it turns about and its height.
pub(super) fn text_frame(k: &EntityKind) -> Option<(f64, Vec2, f64)> {
    match k {
        EntityKind::Text(t) => Some((t.rotation, t.justify_point(), t.height)),
        EntityKind::AttDef(a) => Some((a.text.rotation, a.text.justify_point(), a.text.height)),
        EntityKind::MText(m) => Some((m.rotation, m.insert.xy(), m.height)),
        _ => None,
    }
}

/// `k` with its rotation set to `r` (text objects only).
pub(super) fn with_rotation(k: &EntityKind, r: f64) -> EntityKind {
    let mut k = k.clone();
    match &mut k {
        EntityKind::Text(t) => t.rotation = r,
        EntityKind::AttDef(a) => a.text.rotation = r,
        EntityKind::MText(m) => m.rotation = r,
        _ => {}
    }
    k
}

pub(super) fn bounds_of(d: &Drawing, k: &EntityKind) -> Bounds2 {
    cadcraft_doc::entity_bounds(d, &Entity::new(Handle(0), k.clone()), 0)
}

/// A text object's box in its own frame: the bounds it has unrotated (it turns about its
/// justification point), with that rotation and point. `None` for other objects or empty text.
pub(super) fn text_box(d: &Drawing, k: &EntityKind) -> Option<(Bounds2, f64, Vec2)> {
    let (r, pivot, _) = text_frame(k)?;
    let b = bounds_of(d, &with_rotation(k, 0.0));
    (!b.is_empty() && b.min.is_finite() && b.max.is_finite()).then_some((b, r, pivot))
}

/// The corners of `b` (counter-clockwise from the lower left) turned by `r` about `pivot`.
pub(super) fn corners(b: &Bounds2, r: f64, pivot: Vec2) -> [Vec2; 4] {
    [b.min, Vec2::new(b.max.x, b.min.y), b.max, Vec2::new(b.min.x, b.max.y)].map(|p| p.rotate_about(pivot, r))
}

/// Write a text file the automation roots allow.
pub(super) fn write_text(cmd: &str, path: &str, text: &str) -> Result<()> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        crate::file_access::check_write(path).map_err(|e| bad(cmd, e))?;
        crate::atomic_write::write_atomic_making_folders(std::path::Path::new(path), text.as_bytes()).map_err(|e| bad(cmd, format!("{path}: {e}")))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (path, text);
        Err(bad(cmd, "paths are not available on the web"))
    }
}

/// Read a text file the automation roots allow (at most 64 MB).
pub(super) fn read_text(cmd: &str, path: &str) -> Result<String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        crate::file_access::check_read(path).map_err(|e| bad(cmd, e))?;
        let bytes = crate::capped_read::read_capped(std::path::Path::new(path), 64 << 20).map_err(|e| bad(cmd, format!("{path}: {e}")))?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = path;
        Err(bad(cmd, "paths are not available on the web; pass `text`"))
    }
}

/// The local date and time now: (year, month, day, hour, minute, second).
pub(super) fn local_now() -> (i64, u32, u32, u32, u32, u32) {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let secs = secs + utc_offset(secs);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    (y, m, d, (rem / 3600) as u32, (rem % 3600 / 60) as u32, (rem % 60) as u32)
}

/// The local time zone's offset from UTC in seconds, asked of `date` once (the engine has no
/// time zone database); 0 when that fails.
fn utc_offset(_secs: i64) -> i64 {
    static OFFSET: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    *OFFSET.get_or_init(|| {
        #[cfg(unix)]
        {
            let out = std::process::Command::new("date").arg("+%z").output().ok();
            let t = out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
            let sign = if t.starts_with('-') { -1 } else { 1 };
            let digits: String = t.chars().filter(char::is_ascii_digit).collect();
            if digits.len() == 4 {
                let h: i64 = digits.get(..2).and_then(|v| v.parse().ok()).unwrap_or(0);
                let m: i64 = digits.get(2..).and_then(|v| v.parse().ok()).unwrap_or(0);
                return sign * (h * 3600 + m * 60);
            }
            0
        }
        #[cfg(not(unix))]
        0
    })
}

/// Days since 1970-01-01 to a proleptic Gregorian date (Howard Hinnant's algorithm).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// A date and time in a format such as `dd.MM.yyyy HH:mm` (d, dd, M, MM, yy, yyyy, H, HH, m,
/// mm, s, ss; anything else is kept).
pub(super) fn format_date(fmt: &str, (y, mo, d, h, mi, s): (i64, u32, u32, u32, u32, u32)) -> String {
    let mut out = String::new();
    let cs: Vec<char> = fmt.chars().collect();
    let mut i = 0;
    while let Some(&c) = cs.get(i) {
        let run = cs.get(i..).map_or(0, |r| r.iter().take_while(|x| **x == c).count());
        let piece = match (c, run) {
            ('y', n) if n >= 4 => Some(format!("{y:04}")),
            ('y', _) => Some(format!("{:02}", y.rem_euclid(100))),
            ('M', 1) => Some(mo.to_string()),
            ('M', _) => Some(format!("{mo:02}")),
            ('d', 1) => Some(d.to_string()),
            ('d', _) => Some(format!("{d:02}")),
            ('H', 1) => Some(h.to_string()),
            ('H', _) => Some(format!("{h:02}")),
            ('m', 1) => Some(mi.to_string()),
            ('m', _) => Some(format!("{mi:02}")),
            ('s', 1) => Some(s.to_string()),
            ('s', _) => Some(format!("{s:02}")),
            _ => None,
        };
        match piece {
            Some(p) => {
                out.push_str(&p);
                i += run;
            }
            None => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

/// A case-insensitive wildcard match: `*` any run, `?` any one character, `#` a digit.
pub(super) fn wild(pattern: &str, s: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let t: Vec<char> = s.to_lowercase().chars().collect();
    let (mut pi, mut ti, mut star, mut mark) = (0usize, 0usize, None::<usize>, 0usize);
    while ti < t.len() {
        let pc = p.get(pi).copied();
        let tc = t.get(ti).copied();
        if pc == Some('?') || (pc == Some('#') && tc.is_some_and(|c| c.is_ascii_digit())) || (pc.is_some() && pc == tc && pc != Some('*')) {
            pi += 1;
            ti += 1;
        } else if pc == Some('*') {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(sp) = star {
            pi = sp + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    p.get(pi..).is_some_and(|r| r.iter().all(|c| *c == '*'))
}

#[cfg(test)]
mod tests;
