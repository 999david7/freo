//! Simulation of the extended breadboard parts: how each part enters the nodal equations,
//! its discrete state (flip-flops, relay armature, tripped fuse, thermal shutdown, logic
//! levels), its time behaviour (inductors, motor speed, oscilloscope traces, temperatures)
//! and what it reports (status line, warnings, damage).
//!
//! The nonlinear devices (transistors, MOSFETs, op-amps, regulators) are `El::Dev` elements
//! whose currents and Jacobian come from `bb_models`; Newton–Raphson linearises them at a
//! limited operating point, as SPICE does: junction voltages of a bipolar transistor follow
//! `pnjlim`, the op-amp's tanh argument may cross its linear region at most to the edge.

use super::bb_models::*;
use super::bb_parts::*;
use super::breadboard::*;
use super::devices::LedColor;
use std::collections::HashMap;

/// A nonlinear multi-terminal device in the equations.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DevEq {
    /// terminals C B E
    Bjt(BjtParams),
    /// terminals D G S
    Mos(MosParams),
    /// terminals IN+ IN− OUT V+ V−
    OpAmp(OpAmpParams),
    /// terminals IN GND OUT
    Reg(RegParams),
}

impl DevEq {
    pub fn terminals(&self) -> usize {
        match self {
            DevEq::OpAmp(_) => 5,
            _ => 3,
        }
    }
}

/// Linearisation of a device at the voltages `v` of the last iteration. `lin` keeps the
/// limited variables between iterations and is updated. Returns the currents and Jacobian
/// and the (virtual) terminal voltages they belong to.
pub fn dev_eval(eq: &DevEq, v: &[f64], lin: &mut [f64; 5]) -> (Eval, Vec<f64>) {
    match eq {
        DevEq::Bjt(p) => {
            let s = p.sign;
            let raw_be = s * (v[1] - v[2]);
            let raw_bc = s * (v[1] - v[0]);
            let vcrit = VT * (VT / (std::f64::consts::SQRT_2 * p.is)).ln();
            let be = pnjlim_pub(raw_be, lin[0], VT, vcrit);
            let bc = pnjlim_pub(raw_bc, lin[1], VT, vcrit);
            lin[0] = be;
            lin[1] = bc;
            let e = bjt_eval(p, be, bc);
            // virtual terminal voltages with these junction voltages: E at its actual level
            let ve = v[2];
            let vb = ve + s * be;
            let vc = vb - s * bc;
            (e, vec![vc, vb, ve])
        }
        DevEq::Mos(p) => {
            // limit the gate step to 0.5 V per iteration above threshold (keeps the square law tame)
            let vgs_raw = v[1] - v[2];
            let old = lin[1] - lin[2];
            let vgs = if (vgs_raw - old).abs() > 0.5 && vgs_raw > p.vth { old + 0.5 * (vgs_raw - old).signum() } else { vgs_raw };
            let vv = [v[0], v[2] + vgs, v[2]];
            lin[0] = vv[0];
            lin[1] = vv[1];
            lin[2] = vv[2];
            (mos_eval(p, vv[0], vv[1], vv[2]), vv.to_vec())
        }
        DevEq::OpAmp(p) => {
            let a = [v[0], v[1], v[2], v[3], v[4]];
            let x_new = opamp_x(p, a);
            let x = opamp_limit(x_new, lin[0]);
            lin[0] = x;
            let hi = v[3] - p.drop_hi;
            let lo = v[4] + p.drop_lo;
            let vh = ((hi - lo) / 2.0).max(1e-3);
            let vv = [v[1] + x * vh / p.gain, v[1], v[2], v[3], v[4]];
            lin[1] = vv[2];
            lin[2] = vv[3];
            lin[3] = vv[4];
            lin[4] = vv[0] - vv[1];
            (opamp_eval(p, vv, x), vv.to_vec())
        }
        DevEq::Reg(p) => {
            let vv = [v[0], v[1], v[2]];
            lin[0] = vv[0];
            lin[1] = vv[1];
            lin[2] = vv[2];
            (reg_eval(p, vv, true), vv.to_vec())
        }
    }
}

/// Whether the new solution `v` agrees with the linearisation point kept in `lin`.
/// Whether a device's linearisation point agrees with the new solution. `loose`: also
/// accept bipolar junctions that carry less than 1 nA (see `breadboard::LOOSE_AFTER`).
pub fn dev_converged(eq: &DevEq, v: &[f64], lin: &[f64; 5], loose: bool) -> bool {
    let close = |a: f64, b: f64| (a - b).abs() <= 1e-9 * (1.0 + a.abs());
    match eq {
        DevEq::Bjt(p) => {
            let s = p.sign;
            // per junction: the voltage stands still, or what still moves changes its
            // current by less than a femtoampere (cut-off junctions creep on GMIN)
            let cur = |x: f64| p.is * ((x / VT).min(80.0).exp() - 1.0);
            let still = |raw: f64, old: f64| (raw - old).abs() < 1e-10 || (cur(raw) - cur(old)).abs() < 1e-15 || (loose && cur(raw).abs() < 1e-9 && cur(old).abs() < 1e-9);
            still(s * (v[1] - v[2]), lin[0]) && still(s * (v[1] - v[0]), lin[1])
        }
        DevEq::Mos(_) | DevEq::Reg(_) => close(v[0], lin[0]) && close(v[1], lin[1]) && close(v[2], lin[2]),
        DevEq::OpAmp(p) => {
            let vd = v[0] - v[1];
            ((vd - lin[4]).abs() * p.gain <= 1e-9 * (1.0 + v[2].abs())) && close(v[2], lin[1]) && close(v[3], lin[2]) && close(v[4], lin[3])
        }
    }
}

// ------------------------------------------------------------------ state

/// Oscilloscope recording: time and both channels.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trace {
    pub t: Vec<f64>,
    pub ch: [Vec<f64>; 2],
}

/// Samples kept per oscilloscope.
pub const TRACE_MAX: usize = 40_000;

/// Measurements of one channel over a window.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Measure {
    pub min: f64,
    pub max: f64,
    pub mean: f64,
    pub rms: f64,
    /// from rising crossings of the mean, if there are at least two
    pub freq: Option<f64>,
    /// fraction of the period above the mean
    pub duty: Option<f64>,
}

impl Measure {
    pub fn vpp(&self) -> f64 {
        self.max - self.min
    }
}

impl Trace {
    pub fn push(&mut self, t: f64, a: f64, b: f64) {
        if self.t.last().is_some_and(|l| t < *l) {
            self.clear();
        }
        self.t.push(t);
        self.ch[0].push(a);
        self.ch[1].push(b);
        if self.t.len() > TRACE_MAX {
            let cut = self.t.len() - TRACE_MAX;
            self.t.drain(..cut);
            self.ch[0].drain(..cut);
            self.ch[1].drain(..cut);
        }
    }
    pub fn clear(&mut self) {
        self.t.clear();
        self.ch[0].clear();
        self.ch[1].clear();
    }
    pub fn is_empty(&self) -> bool {
        self.t.is_empty()
    }
    /// Index range of the samples in [t0, t1].
    pub fn range(&self, t0: f64, t1: f64) -> std::ops::Range<usize> {
        let a = self.t.partition_point(|x| *x < t0);
        let b = self.t.partition_point(|x| *x <= t1);
        a..b.max(a)
    }
    /// Measurements of a channel between t0 and t1.
    pub fn measure(&self, ch: usize, t0: f64, t1: f64) -> Option<Measure> {
        let r = self.range(t0, t1);
        if r.len() < 2 {
            return None;
        }
        let ts = &self.t[r.clone()];
        let xs = &self.ch[ch][r];
        let mut m = Measure { min: f64::INFINITY, max: f64::NEG_INFINITY, ..Default::default() };
        // time-weighted mean and rms (trapezoid)
        let mut area = 0.0;
        let mut sq = 0.0;
        let span = ts[ts.len() - 1] - ts[0];
        for k in 0..xs.len() {
            m.min = m.min.min(xs[k]);
            m.max = m.max.max(xs[k]);
            if k > 0 {
                let dt = ts[k] - ts[k - 1];
                area += 0.5 * (xs[k] + xs[k - 1]) * dt;
                sq += 0.5 * (xs[k] * xs[k] + xs[k - 1] * xs[k - 1]) * dt;
            }
        }
        if span > 0.0 {
            m.mean = area / span;
            m.rms = (sq / span).sqrt();
        } else {
            m.mean = xs[0];
            m.rms = xs[0].abs();
        }
        // rising crossings of the middle level (with 10 % hysteresis of the swing)
        let mid = (m.max + m.min) / 2.0;
        let hyst = 0.1 * (m.max - m.min);
        if m.max - m.min > 1e-6 {
            let mut armed = xs[0] < mid - hyst;
            let mut rising = vec![];
            let mut falling = vec![];
            let mut high = xs[0] > mid;
            for k in 1..xs.len() {
                if armed && xs[k] >= mid && xs[k - 1] < mid {
                    let f = (mid - xs[k - 1]) / (xs[k] - xs[k - 1]);
                    rising.push(ts[k - 1] + f * (ts[k] - ts[k - 1]));
                    armed = false;
                    high = true;
                }
                if xs[k] < mid - hyst {
                    armed = true;
                }
                if high && xs[k] < mid && xs[k - 1] >= mid {
                    let f = (xs[k - 1] - mid) / (xs[k - 1] - xs[k]);
                    falling.push(ts[k - 1] + f * (ts[k] - ts[k - 1]));
                    high = false;
                }
            }
            // period from the rising edges; when a window of whole periods starts and ends on
            // rising edges only one of them is inside, then the falling edges give it
            let period = |e: &[f64]| (e.len() >= 2).then(|| (e[e.len() - 1] - e[0]) / (e.len() - 1) as f64).filter(|p| *p > 0.0);
            if let Some(p) = period(&rising).or_else(|| period(&falling)) {
                m.freq = Some(1.0 / p);
                // duty: from a rising edge to the next falling one
                let duty = rising.iter().find_map(|r| falling.iter().find(|f| **f > *r).map(|f| f - r)).or_else(|| falling.first().and_then(|f| rising.iter().find(|r| **r > *f)).map(|r| p - (r - falling[0])));
                if let Some(d) = duty {
                    m.duty = Some((d / p).clamp(0.0, 1.0));
                }
            }
        }
        Some(m)
    }
    /// Trigger point: the last rising crossing of `level` on CH1 that leaves `span` seconds
    /// of samples after it; None if the signal never crosses.
    pub fn trigger(&self, level: f64, span: f64) -> Option<f64> {
        let end = *self.t.last()?;
        let xs = &self.ch[0];
        let mut best = None;
        for k in 1..self.t.len() {
            if xs[k - 1] < level && xs[k] >= level {
                let f = (level - xs[k - 1]) / (xs[k] - xs[k - 1]);
                let t = self.t[k - 1] + f * (self.t[k] - self.t[k - 1]);
                if t + span <= end + 1e-12 {
                    best = Some(t);
                }
            }
        }
        best
    }
}

/// Discrete and dynamic state of one extended part.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DevState {
    /// 555 flip-flop Q, relay armature pulled in, fuse tripped, regulator shut down
    pub latch: bool,
    /// supply present (555, op-amp)
    pub pw: bool,
    /// logic gate outputs
    pub gates: Vec<bool>,
    /// coil / inductor current, A
    pub il: f64,
    /// motor speed, rad/s
    pub omega: f64,
    /// motor shaft angle, rad (for the picture)
    pub angle: f64,
    /// junction temperature, °C (0: not yet set = ambient)
    pub temp: f64,
    /// relay armature travel time spent
    pub timer: f64,
    /// passive buzzer: last current and times of its rising zero crossings
    pub last: f64,
    pub crossings: Vec<f64>,
}

/// State of all extended parts and the log of short events (voltage spikes, trips) that a
/// single time step would not show long enough to read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExtState {
    pub devs: HashMap<u64, DevState>,
    pub events: Vec<(f64, String)>,
}

impl ExtState {
    pub fn dev(&self, id: u64) -> DevState {
        self.devs.get(&id).cloned().unwrap_or_default()
    }
    pub fn log(&mut self, t: f64, s: String) {
        if self.events.last().is_some_and(|(_, l)| *l == s) {
            return;
        }
        self.events.push((t, s));
        if self.events.len() > 50 {
            self.events.remove(0);
        }
    }
}

pub const AMBIENT: f64 = 25.0;
/// 555 output stage: drop below VCC when high, saturation when low, resistance.
pub const NE555_DROP: f64 = 1.7;
pub const NE555_LOW: f64 = 0.1;
pub const NE555_RO: f64 = 10.0;
/// 555 discharge transistor on-resistance, internal divider resistors, supply resistance.
pub const NE555_DIS_R: f64 = 10.0;
pub const NE555_DIV: f64 = 5000.0;
pub const NE555_IQ_R: f64 = 1500.0;
/// LM358 supply current resistance (0,7 mA at 5 V).
pub const LM358_IQ_R: f64 = 7000.0;
/// relay: contact resistance, operate and release time, parallel loss resistance of the coil
pub const CONTACT_R: f64 = 0.05;
pub const RELAY_OPERATE: f64 = 0.010;
pub const RELAY_RELEASE: f64 = 0.005;
pub const RELAY_RP: f64 = 10_000.0;
/// inductor parallel loss resistance
pub const INDUCTOR_RP: f64 = 100_000.0;
/// active buzzer: junction plus series resistance (≈ 25 mA at 5 V)
pub const BUZZER_R: f64 = 170.0;
/// passive buzzer coil resistance
pub const PASSIVE_R: f64 = 16.0;
/// polyfuse tripped resistance
pub const FUSE_TRIPPED_R: f64 = 1000.0;
/// function generator output resistance, scope input resistance
pub const GEN_R: f64 = 50.0;
pub const SCOPE_R: f64 = 1e6;

pub fn fuse_r(amps: f64) -> f64 {
    0.25 / amps
}

/// Regulator thermal resistance junction–ambient.
pub fn reg_rth(model: RegType, heatsink: bool) -> f64 {
    match (model, heatsink) {
        (RegType::L7805, false) => 65.0,
        (RegType::L7805, true) => 15.0,
        (RegType::Ams1117, false) => 90.0,
        (RegType::Ams1117, true) => 40.0,
    }
}

/// Thermal time constant of a regulator, s.
pub fn reg_tau(heatsink: bool) -> f64 {
    if heatsink {
        20.0
    } else {
        6.0
    }
}

/// Maximum supply voltage of an IC.
pub fn ic_max_volts(e: &ExtPart) -> Option<f64> {
    match e {
        ExtPart::OpAmp => Some(32.0),
        ExtPart::Logic { .. } => Some(7.0),
        ExtPart::Timer555 => Some(16.0),
        _ => None,
    }
}

const SEGMENTS: [&str; 8] = ["a", "b", "c", "d", "e", "f", "g", "dp"];

/// Junction parameters of the part's LEDs and diodes, by junction key.
pub fn zener_forward() -> DiodeParams {
    DiodeParams { is: 1.5e-14, n: 1.0, rs: 1.0 }
}

pub fn zener_reverse(z: ZenerType) -> (DiodeParams, f64) {
    let (is, n, off) = z.breakdown();
    (DiodeParams { is, n, rs: 1e-3 }, off)
}

pub fn body_diode() -> DiodeParams {
    DiodeParams { is: 2.5e-12, n: 1.0, rs: 0.02 }
}

/// Avalanche junction used for breakdown clamps.
pub fn avalanche() -> DiodeParams {
    DiodeParams { is: 1e-12, n: 1.0, rs: 0.5 }
}

pub fn bjt_breakdown(p: &BjtParams) -> f64 {
    p.vceo * 1.2
}

pub fn buzzer_diode() -> DiodeParams {
    DiodeParams { is: 2.52e-9, n: 1.752, rs: BUZZER_R }
}

// ------------------------------------------------------------------ stamping

/// Where a part's elements go.
pub struct Stamp<'a> {
    pub els: &'a mut Vec<El>,
    pub nodes: &'a mut usize,
    pub diodes: &'a mut Vec<DiodeParams>,
    /// (part, junction key) → (internal node, diode index)
    pub ext_j: &'a mut HashMap<(u64, u8), (usize, usize)>,
    pub devs: &'a mut usize,
}

impl Stamp<'_> {
    pub fn node(&mut self) -> usize {
        let n = *self.nodes;
        *self.nodes += 1;
        n
    }
    pub fn g(&mut self, a: usize, b: usize, g: f64) {
        self.els.push(El::G { a, b, g });
    }
    pub fn r(&mut self, a: usize, b: usize, r: f64) {
        self.g(a, b, 1.0 / r.max(1e-6));
    }
    pub fn src(&mut self, p: usize, n: usize, v: f64, g: f64) {
        self.els.push(El::Src { p, n, v, g });
    }
    /// Internal offset voltage of a device model (not a supply).
    pub fn offset(&mut self, p: usize, n: usize, v: f64, g: f64) {
        self.els.push(El::Off { p, n, v, g });
    }
    pub fn cur(&mut self, p: usize, n: usize, i: f64) {
        self.els.push(El::Cur { p, n, i });
    }
    /// Diode from a to k with series resistance; registered under (id, key).
    pub fn diode(&mut self, a: usize, k: usize, d: DiodeParams, id: u64, key: u8) {
        let mid = self.node();
        let idx = self.diodes.len();
        self.els.push(El::G { a, b: mid, g: 1.0 / d.rs.max(1e-6) });
        self.els.push(El::D { a: mid, k, is: d.is, nvt: d.n * VT, idx });
        self.diodes.push(d);
        self.ext_j.insert((id, key), (mid, idx));
    }
    pub fn dev(&mut self, eq: DevEq, n: &[usize]) {
        let mut nn = [0usize; 5];
        nn[..n.len()].copy_from_slice(n);
        let idx = *self.devs;
        *self.devs += 1;
        self.els.push(El::Dev { eq, n: nn, idx });
    }
}

/// Node of a pin by name.
fn pin_of(e: &ExtPart, pins: &[usize], name: &str) -> usize {
    let names = e.pin_names();
    names.iter().position(|n| n == name).map(|k| pins[k]).unwrap_or(pins[0])
}

/// Adds the elements of an extended part.
pub fn stamp(s: &mut Stamp, p: &Part, e: &ExtPart, pins: &[usize], st: &DevState, t: f64, dt: Option<f64>) {
    let pn = |name: &str| pin_of(e, pins, name);
    let id = p.id;
    match e {
        ExtPart::Transistor { model } => {
            let bp = model.params();
            let (c, b, em) = (pn("C"), pn("B"), pn("E"));
            if p.broken {
                // failed short collector–emitter, base open
                s.r(c, em, 1.0);
                return;
            }
            s.dev(DevEq::Bjt(bp), &[c, b, em]);
            // collector–emitter avalanche (clamps inductive kicks)
            let m = s.node();
            if bp.sign > 0.0 {
                s.offset(c, m, bjt_breakdown(&bp), 1e3);
                s.diode(m, em, avalanche(), id, 0);
            } else {
                s.offset(em, m, bjt_breakdown(&bp), 1e3);
                s.diode(m, c, avalanche(), id, 0);
            }
        }
        ExtPart::Mosfet { model } => {
            let mp = model.params();
            let (d, g, so) = (pn("D"), pn("G"), pn("S"));
            if p.broken {
                // oxide punched through: drain, gate and source shorted
                s.r(d, so, 0.5);
                s.r(g, so, 100.0);
                return;
            }
            s.dev(DevEq::Mos(mp), &[d, g, so]);
            s.diode(so, d, body_diode(), id, 0);
            let m = s.node();
            s.offset(d, m, mp.vds_max * 1.1, 1e3);
            s.diode(m, so, avalanche(), id, 1);
        }
        ExtPart::Zener { model } => {
            let (a, k) = (pn("A"), pn("K"));
            if p.broken {
                // Zener diodes fail short
                s.r(a, k, 0.5);
                return;
            }
            s.diode(a, k, zener_forward(), id, 0);
            let (rev, off) = zener_reverse(*model);
            let m = s.node();
            s.offset(k, m, off, 1e3);
            s.diode(m, a, rev, id, 1);
            s.ext_j.insert((id, 11), (m, usize::MAX));
        }
        ExtPart::Regulator { model, .. } => {
            let rp = model.params();
            let (i, g, o) = (pn("IN"), pn("GND"), pn("OUT"));
            if p.broken {
                return;
            }
            s.g(i, g, rp.iq / 7.0);
            if !st.latch {
                s.dev(DevEq::Reg(rp), &[i, g, o]);
            }
        }
        ExtPart::OpAmp => {
            let (vcc, gnd) = (pn("VCC"), pn("GND"));
            if p.broken {
                return;
            }
            s.r(vcc, gnd, LM358_IQ_R);
            for (ip, im, out) in [("IN1+", "IN1-", "OUT1"), ("IN2+", "IN2-", "OUT2")] {
                let (a, b, o) = (pn(ip), pn(im), pn(out));
                if st.pw {
                    s.dev(DevEq::OpAmp(LM358), &[a, b, o, vcc, gnd]);
                }
            }
        }
        ExtPart::Logic { chip } => {
            let (vcc, gnd) = (pn("VCC"), pn("GND"));
            if p.broken {
                return;
            }
            s.r(vcc, gnd, 1e6);
            for (k, (_, out)) in chip.gates().iter().enumerate() {
                let y = pn(out);
                let high = st.gates.get(k).copied().unwrap_or(false);
                if high {
                    s.r(vcc, y, HC_RO);
                } else {
                    s.r(y, gnd, HC_RO);
                }
            }
        }
        ExtPart::Timer555 => {
            let (vcc, gnd, ctrl, out, dis) = (pn("VCC"), pn("GND"), pn("CTRL"), pn("OUT"), pn("DIS"));
            if p.broken {
                return;
            }
            s.r(vcc, gnd, NE555_IQ_R);
            let third = s.node();
            s.r(vcc, ctrl, NE555_DIV);
            s.r(ctrl, third, NE555_DIV);
            s.r(third, gnd, NE555_DIV);
            // the lower comparator's reference is read back from this node in `update`
            s.ext_j.insert((id, 100), (third, usize::MAX));
            if st.pw {
                if st.latch {
                    s.src(vcc, out, NE555_DROP, 1.0 / NE555_RO);
                } else {
                    s.src(out, gnd, NE555_LOW, 1.0 / NE555_RO);
                    s.r(dis, gnd, NE555_DIS_R);
                }
            }
        }
        ExtPart::SevenSeg { color } => {
            let com = pn("COM");
            for (k, seg) in SEGMENTS.iter().enumerate() {
                if p.broken {
                    break;
                }
                s.diode(pn(seg), com, led_params(*color), id, k as u8);
            }
        }
        ExtPart::RgbLed => {
            if p.broken {
                return;
            }
            let k = pn("-");
            for (key, (pin, c)) in [("R", LedColor::Red), ("G", LedColor::Green), ("B", LedColor::Blue)].iter().enumerate() {
                s.diode(pn(pin), k, led_params(*c), id, key as u8);
            }
        }
        ExtPart::Relay => {
            let (a1, a2, com, nc, no) = (pn("A1"), pn("A2"), pn("COM"), pn("NC"), pn("NO"));
            if !p.broken {
                coil(s, a1, a2, SRD_05VDC.l, SRD_05VDC.r, RELAY_RP, st.il, dt);
            }
            s.r(com, if st.latch { no } else { nc }, CONTACT_R);
        }
        ExtPart::Inductor { henry, ohms } => {
            let (a, b) = (pn("1"), pn("2"));
            if p.broken {
                return;
            }
            coil(s, a, b, *henry, *ohms, INDUCTOR_RP, st.il, dt);
        }
        ExtPart::Motor => {
            let (a, b) = (pn("+"), pn("-"));
            if p.broken {
                return;
            }
            let m = MOTOR_130;
            match dt {
                None => s.r(a, b, m.r_steady()),
                Some(dt) => {
                    let (g, ve) = motor_norton(&m, st.omega, dt);
                    s.src(a, b, ve, g);
                }
            }
        }
        ExtPart::Buzzer { active } => {
            let (a, b) = (pn("+"), pn("-"));
            if p.broken {
                return;
            }
            if *active {
                s.diode(a, b, buzzer_diode(), id, 0);
            } else {
                s.r(a, b, PASSIVE_R);
            }
        }
        ExtPart::Ldr { lux } => {
            if !p.broken {
                s.r(pn("1"), pn("2"), ldr_ohms(*lux));
            }
        }
        ExtPart::Ntc { celsius } => {
            if !p.broken {
                s.r(pn("1"), pn("2"), ntc_ohms(*celsius));
            }
        }
        ExtPart::Fuse { amps } => {
            s.r(pn("1"), pn("2"), if st.latch { FUSE_TRIPPED_R } else { fuse_r(*amps) });
        }
        ExtPart::FunctionGen { gen } => {
            s.src(pn("OUT"), pn("COM"), gen.volts(t), 1.0 / GEN_R);
        }
        ExtPart::Scope { .. } => {
            let g = pn("GND");
            s.r(pn("CH1"), g, SCOPE_R);
            s.r(pn("CH2"), g, SCOPE_R);
        }
    }
}

/// Inductor with winding resistance `r` and parallel loss resistance `rp`: DC a resistor,
/// in a time step the backward-Euler companion (conductance and current source).
fn coil(s: &mut Stamp, a: usize, b: usize, l: f64, r: f64, rp: f64, il: f64, dt: Option<f64>) {
    s.r(a, b, rp);
    match dt {
        None => s.r(a, b, r.max(1e-3)),
        Some(dt) => {
            let (g, i0) = coil_companion(l, r, il, dt);
            s.g(a, b, g);
            // the stored current keeps flowing from a to b
            s.cur(b, a, i0);
        }
    }
}

/// Backward Euler for v = L di/dt + R i: i' = g·v + i0.
pub fn coil_companion(l: f64, r: f64, il: f64, dt: f64) -> (f64, f64) {
    let k = 1.0 + dt * r / l;
    (dt / l / k, il / k)
}

/// Motor in a time step: i = g·(v − ve), with the speed solved implicitly.
pub fn motor_norton(m: &MotorParams, omega: f64, dt: f64) -> (f64, f64) {
    let a = dt * m.k / (m.j * m.r);
    let c = 1.0 + dt * m.b / m.j + dt * m.k * m.k / (m.j * m.r);
    let g = (1.0 - m.k * a / c) / m.r;
    let ve = m.k * omega / (c * m.r * g);
    (g, ve)
}

/// Motor speed after a step with terminal voltage v.
pub fn motor_omega(m: &MotorParams, omega: f64, v: f64, dt: f64) -> f64 {
    let a = dt * m.k / (m.j * m.r);
    let c = 1.0 + dt * m.b / m.j + dt * m.k * m.k / (m.j * m.r);
    (omega + a * v) / c
}

// ------------------------------------------------------------------ discrete updates

/// Read access to the solved node voltages of one pass.
pub struct View<'a> {
    pub v: &'a [f64],
    pub ext_j: &'a HashMap<(u64, u8), (usize, usize)>,
}

impl View<'_> {
    pub fn at(&self, n: usize) -> f64 {
        self.v.get(n).copied().unwrap_or(0.0)
    }
}

/// Logic level read by a 74HC input (threshold half the supply).
pub fn hc_level(v: f64, vcc: f64) -> bool {
    v > 0.5 * vcc
}

/// Updates the discrete state from a solved pass; true if anything changed (the step is
/// then solved again). `dt` is Some in time steps.
pub fn update(p: &Part, e: &ExtPart, pins: &[usize], view: &View, st: &mut DevState, dt: Option<f64>) -> bool {
    let pn = |name: &str| pin_of(e, pins, name);
    let d = |a: &str, b: &str| view.at(pn(a)) - view.at(pn(b));
    if p.broken {
        return false;
    }
    match e {
        ExtPart::Timer555 => {
            let vs = d("VCC", "GND");
            let pw = vs >= 4.0;
            let mut changed = pw != st.pw;
            st.pw = pw;
            if pw {
                let gnd = view.at(pn("GND"));
                let vctrl = view.at(pn("CTRL")) - gnd;
                let third = view.ext_j.get(&(p.id, 100)).map_or(vctrl / 2.0, |j| view.at(j.0) - gnd);
                let set = view.at(pn("TRIG")) - gnd < third;
                let reset_cmp = view.at(pn("THR")) - gnd > vctrl;
                let reset_pin = view.at(pn("RESET")) - gnd < 0.7;
                let q = if reset_pin {
                    false
                } else if set {
                    true
                } else if reset_cmp {
                    false
                } else {
                    st.latch
                };
                if q != st.latch {
                    st.latch = q;
                    changed = true;
                }
            }
            changed
        }
        ExtPart::OpAmp => {
            let pw = d("VCC", "GND") >= 3.0;
            let changed = pw != st.pw;
            st.pw = pw;
            changed
        }
        ExtPart::Logic { chip } => {
            let n = chip.gates().len();
            let mut changed = false;
            if st.gates.len() != n {
                st.gates = vec![false; n];
                changed = true;
            }
            // in time steps the outputs follow one step later (propagation delay)
            if dt.is_none() {
                let outs = logic_outputs(chip, &|name: &str| view.at(pn(name)), view.at(pn("VCC")), view.at(pn("GND")));
                if outs != st.gates {
                    st.gates = outs;
                    changed = true;
                }
            }
            changed
        }
        ExtPart::Relay => {
            if dt.is_some() {
                return false;
            }
            let i = d("A1", "A2").abs() / SRD_05VDC.r;
            let want = relay_want(i, st.latch);
            if want != st.latch {
                st.latch = want;
                return true;
            }
            false
        }
        ExtPart::Fuse { amps } => {
            let r = if st.latch { FUSE_TRIPPED_R } else { fuse_r(*amps) };
            let i = d("1", "2").abs() / r;
            if !st.latch && i > 2.0 * amps {
                st.latch = true;
                return true;
            }
            false
        }
        ExtPart::Regulator { model, heatsink } => {
            if dt.is_some() || st.latch {
                return false;
            }
            let rp = model.params();
            let p_w = reg_power(&rp, d("IN", "GND"), d("OUT", "GND"), reg_out_current(&rp, view, pins, e));
            if AMBIENT + p_w * reg_rth(*model, *heatsink) > 150.0 {
                st.latch = true;
                return true;
            }
            false
        }
        _ => false,
    }
}

/// Outputs of all gates of a chip from its input voltages.
pub fn logic_outputs(chip: &LogicChip, v: &dyn Fn(&str) -> f64, vcc: f64, gnd: f64) -> Vec<bool> {
    let supply = vcc - gnd;
    chip.gates()
        .iter()
        .map(|(ins, _)| {
            if supply < 1.5 {
                return false;
            }
            let levels: Vec<bool> = ins.iter().map(|i| hc_level(v(i) - gnd, supply)).collect();
            chip.logic(&levels)
        })
        .collect()
}

/// Relay armature: pulls in above the pull-in current, drops out below the drop-out current.
pub fn relay_want(i: f64, on: bool) -> bool {
    if i >= SRD_05VDC.pull_in {
        true
    } else if i <= SRD_05VDC.drop_out {
        false
    } else {
        on
    }
}

/// Current out of a regulator's OUT pin (from the device equation).
fn reg_out_current(rp: &RegParams, view: &View, pins: &[usize], e: &ExtPart) -> f64 {
    let pn = |name: &str| pin_of(e, pins, name);
    let ev = reg_eval(rp, [view.at(pn("IN")), view.at(pn("GND")), view.at(pn("OUT"))], true);
    -ev.i[2]
}

pub fn reg_power(rp: &RegParams, vin: f64, vout: f64, iout: f64) -> f64 {
    ((vin - vout) * iout).max(0.0) + vin.max(0.0) * rp.iq
}

/// After a time step: integrates speeds, currents and temperatures, records traces,
/// updates delayed logic outputs and the relay armature. Events go to `log`.
pub fn post_step(p: &Part, e: &ExtPart, pins: &[usize], view: &View, st: &mut DevState, t: f64, dt: f64, log: &mut Vec<String>) {
    let pn = |name: &str| pin_of(e, pins, name);
    let d = |a: &str, b: &str| view.at(pn(a)) - view.at(pn(b));
    match e {
        ExtPart::Relay => {
            let v = d("A1", "A2");
            if !p.broken {
                let (g, i0) = coil_companion(SRD_05VDC.l, SRD_05VDC.r, st.il, dt);
                st.il = g * v + i0;
            } else {
                st.il = 0.0;
            }
            if v.abs() > 30.0 {
                log.push(format!("{}: Spannungsspitze {:.0} V an der Spule beim Abschalten – Freilaufdiode (z. B. 1N4007) parallel zur Spule fehlt.", p.label, v.abs()));
            }
            let want = relay_want(st.il.abs(), st.latch);
            if want != st.latch {
                st.timer += dt;
                let need = if want { RELAY_OPERATE } else { RELAY_RELEASE };
                if st.timer >= need - 1e-12 {
                    st.latch = want;
                    st.timer = 0.0;
                }
            } else {
                st.timer = 0.0;
            }
        }
        ExtPart::Inductor { henry, ohms } => {
            let v = d("1", "2");
            if !p.broken {
                let (g, i0) = coil_companion(*henry, *ohms, st.il, dt);
                st.il = g * v + i0;
            }
            if v.abs() > 50.0 {
                log.push(format!("{}: Induktionsspannung {:.0} V – der Strom durch die Spule wurde abrupt unterbrochen.", p.label, v.abs()));
            }
        }
        ExtPart::Motor => {
            let v = d("+", "-");
            let m = MOTOR_130;
            if p.broken {
                st.omega *= (-dt * m.b / m.j).exp();
            } else {
                st.omega = motor_omega(&m, st.omega, v, dt);
            }
            st.angle = (st.angle + st.omega * dt) % std::f64::consts::TAU;
        }
        ExtPart::Logic { chip } => {
            st.gates = logic_outputs(chip, &|name: &str| view.at(pn(name)), view.at(pn("VCC")), view.at(pn("GND")));
        }
        ExtPart::Regulator { model, heatsink } => {
            if st.temp == 0.0 {
                st.temp = AMBIENT;
            }
            let rp = model.params();
            let iout = if st.latch { 0.0 } else { reg_out_current(&rp, view, pins, e) };
            let pw = reg_power(&rp, d("IN", "GND"), d("OUT", "GND"), iout);
            let target = AMBIENT + pw * reg_rth(*model, *heatsink);
            let tau = reg_tau(*heatsink);
            st.temp = target + (st.temp - target) * (-dt / tau).exp();
            if !st.latch && st.temp > 150.0 {
                st.latch = true;
                log.push(format!("{}: Übertemperatur ({:.0} °C) – thermische Abschaltung, Kühlkörper nötig.", p.label, st.temp));
            } else if st.latch && st.temp < 130.0 {
                st.latch = false;
            }
        }
        ExtPart::Fuse { amps } => {
            let r = if st.latch { FUSE_TRIPPED_R } else { fuse_r(*amps) };
            let i = d("1", "2").abs() / r;
            if st.latch && i < 1e-3 {
                st.latch = false;
            }
        }
        ExtPart::Buzzer { active: false } => {
            let i = d("+", "-") / PASSIVE_R;
            if st.last <= 1e-3 && i > 1e-3 {
                st.crossings.push(t);
                if st.crossings.len() > 64 {
                    st.crossings.remove(0);
                }
            }
            st.last = i;
            st.crossings.retain(|c| t - c < 0.25);
        }
        _ => {}
    }
}

// ------------------------------------------------------------------ results

/// Everything `results` needs to know about the solved circuit.
pub struct Ctx<'a> {
    pub view: View<'a>,
    pub defined: &'a dyn Fn(usize) -> bool,
    pub dt: Option<f64>,
    pub t: f64,
    /// oscilloscope recordings of a running simulation
    pub traces: Option<&'a HashMap<u64, Trace>>,
}

fn seg_ma(ctx: &Ctx, anode: usize, id: u64, key: u8, rs: f64) -> f64 {
    match ctx.view.ext_j.get(&(id, key)) {
        Some((mid, _)) => (ctx.view.at(anode) - ctx.view.at(*mid)) / rs * 1000.0,
        None => 0.0,
    }
}

fn glow_of(ma: f64) -> f32 {
    if ma > 0.02 {
        ((ma / LED_MAX_MA).sqrt() as f32).clamp(0.18, 1.0)
    } else {
        0.0
    }
}

/// Lamp names of a seven-segment display / RGB LED in `PartState::lamps`.
pub fn lamp_names(e: &ExtPart) -> Vec<&'static str> {
    match e {
        ExtPart::SevenSeg { .. } => SEGMENTS.to_vec(),
        ExtPart::RgbLed => vec!["R", "G", "B"],
        _ => vec![],
    }
}

/// State of an extended part after the solve; warnings are appended to `warn`.
pub fn results(p: &Part, e: &ExtPart, pins: &[usize], ctx: &Ctx, stt: &DevState, warn: &mut Vec<String>) -> PartState {
    let pn = |name: &str| pin_of(e, pins, name);
    let v = |name: &str| ctx.view.at(pn(name));
    let d = |a: &str, b: &str| v(a) - v(b);
    let mut w = |s: String| {
        if !warn.contains(&s) {
            warn.push(s);
        }
    };
    let name = format!("{} ({})", p.label, e.name());
    let mut st = PartState::default();
    if p.broken {
        st.damaged = true;
        st.destroyed = true;
        st.status = match e {
            ExtPart::Transistor { .. } => "defekt – Kollektor–Emitter durchlegiert".into(),
            ExtPart::Mosfet { .. } => "defekt – Gateoxid durchgeschlagen, Kurzschluss".into(),
            ExtPart::Zener { .. } => "defekt – kurzgeschlossen".into(),
            _ => "defekt – ersetzen".into(),
        };
        st.volts = match e.pin_names().len() {
            0 | 1 => 0.0,
            _ => ctx.view.at(pins[0]) - ctx.view.at(pins[1]),
        };
        return st;
    }
    match e {
        ExtPart::Transistor { model } => {
            let bp = model.params();
            let s = bp.sign;
            let (vc, vb, ve) = (v("C"), v("B"), v("E"));
            let (ic, ib, _) = ebers_moll(&bp, s * (vb - ve), s * (vb - vc));
            let (ic, ib) = (s * ic, s * ib);
            let vce = vc - ve;
            let vbe = vb - ve;
            st.volts = vce;
            st.ma = ic * 1000.0;
            st.mw = (vce * ic + vbe * ib) * 1000.0;
            let icm = ic.abs() * 1000.0;
            let ibm = ib.abs() * 1000.0;
            let mode = if s * vbe < 0.5 {
                "sperrt"
            } else if s * vce < 0.25 {
                "gesättigt (Schalter ein)"
            } else if s * (vb - vc) > 0.5 && s * vbe < 0.5 {
                "invers"
            } else {
                "aktiv (verstärkt)"
            };
            st.status = format!("{mode} · I_C {} · I_B {} · U_CE {}", fmt_ma(icm), fmt_ma(ibm), fmt_v(vce.abs()));
            if icm > 0.05 && ibm > 1e-6 {
                st.reading = Some(format!("β = {:.0}", icm / ibm));
            }
            if s * (vc - ve) < -0.3 && (s * (vb - vc)) > 0.5 && icm > 0.01 {
                w(format!("{name}: arbeitet invers – Kollektor und Emitter vertauscht? Pinbelegung {} prüfen (flache Seite vorn).", model.pins().join("-")));
            }
            if ibm > 50.0 {
                st.destroyed = true;
                w(format!("{name}: Basisstrom {:.0} mA – Basiswiderstand fehlt, die Basis-Emitter-Strecke brennt durch.", ibm));
            }
            if icm > bp.ic_max * 2000.0 || st.mw > bp.p_max * 2000.0 {
                st.destroyed = true;
                w(format!("{name}: {} / {:.0} mW – weit über den Grenzwerten ({:.0} mA, {:.0} mW), der Transistor wird zerstört.", fmt_ma(icm), st.mw, bp.ic_max * 1000.0, bp.p_max * 1000.0));
            } else if icm > bp.ic_max * 1000.0 {
                w(format!("{name}: Kollektorstrom {} – über dem Grenzwert {:.0} mA.", fmt_ma(icm), bp.ic_max * 1000.0));
            } else if st.mw > bp.p_max * 1000.0 {
                w(format!("{name}: Verlustleistung {:.0} mW – über {:.0} mW, wird sehr heiß.", st.mw, bp.p_max * 1000.0));
            }
            if s * vce > bp.vceo {
                w(format!("{name}: U_CE {} über der Sperrspannung {:.0} V – Durchbruch.", fmt_v(vce.abs()), bp.vceo));
            }
            if !(ctx.defined)(pn("B")) {
                w(format!("{name}: Basis offen – ohne Basisstrom bleibt der Transistor gesperrt."));
            }
        }
        ExtPart::Mosfet { model } => {
            let mp = model.params();
            let (vd, vg, vs) = (v("D"), v("G"), v("S"));
            let ev = mos_eval(&mp, vd, vg, vs);
            let body = ctx.view.ext_j.get(&(p.id, 0)).map_or(0.0, |(mid, _)| (ctx.view.at(pn("S")) - ctx.view.at(*mid)) / body_diode().rs);
            let id_a = ev.i[0] - body;
            st.volts = vd - vs;
            st.ma = id_a * 1000.0;
            st.mw = (st.volts * id_a).abs() * 1000.0;
            let vgs = vg - vs;
            let mode = if vgs < mp.vth - 0.3 {
                "sperrt"
            } else if vd - vs < vgs - mp.vth {
                "leitet (linear, R_DS(on))"
            } else {
                "Sättigung (Stromquelle)"
            };
            st.status = format!("{mode} · U_GS {} · I_D {}", fmt_v(vgs), fmt_ma(st.ma.abs()));
            if !(ctx.defined)(pn("G")) {
                w(format!("{name}: Gate offen – der MOSFET schaltet zufällig. Pulldown-Widerstand (10 kΩ) von G nach S einbauen."));
            }
            if vgs.abs() > mp.vgs_max {
                st.destroyed = true;
                w(format!("{name}: U_GS {} über ±{:.0} V – das Gateoxid schlägt durch.", fmt_v(vgs.abs()), mp.vgs_max));
            }
            if st.ma.abs() > mp.id_max * 2000.0 || st.mw > mp.p_max * 2000.0 {
                st.destroyed = true;
                w(format!("{name}: {} / {:.0} mW – der MOSFET wird zerstört.", fmt_ma(st.ma.abs()), st.mw));
            } else if st.mw > mp.p_max * 1000.0 {
                w(format!("{name}: {:.0} mW Verlustleistung – über {:.1} W, Kühlkörper nötig oder Gate-Spannung zu klein.", st.mw, mp.p_max).replace('.', ","));
            }
            if *model == MosType::N2n7000 && vgs > 0.0 && vgs < 4.5 && st.ma.abs() > 50.0 {
                w(format!("{name}: bei U_GS {} nicht voll durchgesteuert (2N7000 braucht ≈ 5–10 V).", fmt_v(vgs)));
            }
        }
        ExtPart::Zener { model } => {
            let a = pn("A");
            let k = pn("K");
            let fwd = seg_ma(ctx, a, p.id, 0, zener_forward().rs);
            let rev = match (ctx.view.ext_j.get(&(p.id, 11)), ctx.view.ext_j.get(&(p.id, 1))) {
                (Some((m, _)), Some((mid, _))) => (ctx.view.at(*m) - ctx.view.at(*mid)) / zener_reverse(*model).0.rs * 1000.0,
                _ => 0.0,
            };
            st.volts = ctx.view.at(a) - ctx.view.at(k);
            st.ma = fwd - rev;
            st.mw = (st.volts * st.ma).abs();
            st.status = if rev > 0.05 {
                format!("Durchbruch · U_Z {} · {}", fmt_v(-st.volts), fmt_ma(rev))
            } else if fwd > 0.05 {
                format!("Durchlass · {} · {}", fmt_v(st.volts), fmt_ma(fwd))
            } else {
                format!("sperrt · {}", fmt_v(st.volts))
            };
            if st.mw > 1000.0 {
                st.destroyed = true;
                w(format!("{name}: {:.0} mW – über 0,5 W, die Z-Diode legiert durch. Vorwiderstand vergrößern.", st.mw));
            } else if st.mw > 500.0 {
                w(format!("{name}: {:.0} mW – an der Grenze von 0,5 W.", st.mw));
            }
            let _ = model;
        }
        ExtPart::Regulator { model, heatsink } => {
            let rp = model.params();
            let vin = d("IN", "GND");
            let vout = d("OUT", "GND");
            let iout = if stt.latch { 0.0 } else { reg_out_current(&rp, &ctx.view, pins, e) };
            st.volts = vout;
            st.ma = iout * 1000.0;
            let pw = reg_power(&rp, vin, vout, iout);
            st.mw = pw * 1000.0;
            let temp = if ctx.dt.is_some() && stt.temp > 0.0 { stt.temp } else { AMBIENT + pw * reg_rth(*model, *heatsink) };
            let dropout = vin - rp.vout < rp.dropout - 0.05 && vin > 0.5;
            st.status = if stt.latch {
                format!("thermische Abschaltung · {:.0} °C", temp)
            } else if vin < 0.5 {
                "keine Eingangsspannung".into()
            } else if dropout {
                format!("Dropout · U_aus {} (U_ein zu klein)", fmt_v(vout))
            } else {
                format!("regelt · {} · {} · {:.0} °C", fmt_v(vout), fmt_ma(st.ma), temp)
            };
            st.reading = Some(format!("{:.0} °C", temp));
            if stt.latch {
                w(format!("{name}: Übertemperatur – der Regler schaltet ab ({:.1} W Verlust). Kühlkörper oder kleinere Eingangsspannung.", pw).replace('.', ","));
            } else if dropout {
                w(format!("{name}: Eingang {} – mindestens {} nötig, der Ausgang regelt nicht.", fmt_v(vin), fmt_v(rp.vout + rp.dropout)));
            }
            if vin > rp.vin_max {
                st.destroyed = true;
                w(format!("{name}: {} am Eingang – höchstens {:.0} V.", fmt_v(vin), rp.vin_max));
            }
            if vin < -0.5 {
                w(format!("{name}: Eingang verpolt ({}).", fmt_v(vin)));
            }
            if iout > rp.i_max {
                w(format!("{name}: {} Laststrom – über {} A.", fmt_ma(st.ma), num(rp.i_max)));
            }
            if (ctx.defined)(pn("OUT")) && (ctx.defined)(pn("IN")) && vout > vin + 0.7 {
                w(format!("{name}: Ausgang höher als Eingang – Schutzdiode von OUT nach IN vorsehen."));
            }
        }
        ExtPart::OpAmp => {
            let vs = d("VCC", "GND");
            st.volts = vs;
            let mut parts = vec![];
            for (k, (ip, im, out)) in [("IN1+", "IN1-", "OUT1"), ("IN2+", "IN2-", "OUT2")].iter().enumerate() {
                let vo = d(out, "GND");
                let used = (ctx.defined)(pn(ip)) || (ctx.defined)(pn(im));
                if !used {
                    continue;
                }
                let hi = vs - LM358.drop_hi;
                let sat = if vo > hi - 0.05 {
                    " (obere Grenze)"
                } else if vo < LM358.drop_lo + 0.02 {
                    " (untere Grenze)"
                } else {
                    ""
                };
                parts.push(format!("OP{}: {}{}", k + 1, fmt_v(vo), sat));
                for pin in [ip, im] {
                    if (ctx.defined)(pn(pin)) && d(pin, "GND") > vs - 1.5 + 1e-9 && stt.pw {
                        w(format!("{name}: {pin} = {} liegt über dem Gleichtaktbereich (bis VCC − 1,5 V = {}).", fmt_v(d(pin, "GND")), fmt_v(vs - 1.5)));
                    }
                }
                if !(ctx.defined)(pn(ip)) || !(ctx.defined)(pn(im)) {
                    w(format!("{name}: {} offen – ein Eingang des Verstärkers {} hängt in der Luft.", if !(ctx.defined)(pn(ip)) { ip } else { im }, k + 1));
                }
                let io = opamp_out_current(&ctx.view, pins, e, k);
                if io.abs() > LM358.i_short * 0.9 {
                    w(format!("{name}: Ausgang {} in der Strombegrenzung (≈ 40 mA) – Last zu groß oder Kurzschluss.", out));
                }
            }
            st.status = if !stt.pw { format!("keine Versorgung (VCC {} – mindestens 3 V)", fmt_v(vs)) } else if parts.is_empty() { format!("versorgt mit {}", fmt_v(vs)) } else { parts.join(" · ") };
            if vs > 32.0 {
                st.destroyed = true;
                w(format!("{name}: {} Versorgung – höchstens 32 V.", fmt_v(vs)));
            }
            if vs < -0.3 {
                w(format!("{name}: Versorgung verpolt – Pin 8 an Plus, Pin 4 an Minus."));
            }
        }
        ExtPart::Logic { chip } => {
            let vs = d("VCC", "GND");
            st.volts = vs;
            let mut outs = vec![];
            for (k, (ins, out)) in chip.gates().iter().enumerate() {
                let high = stt.gates.get(k).copied().unwrap_or(false);
                let used = ins.iter().any(|i| (ctx.defined)(pn(i))) || (ctx.defined)(pn(out));
                if !used {
                    continue;
                }
                outs.push(format!("{}={}", out, if high { 1 } else { 0 }));
                for i in ins {
                    let vi = d(i, "GND");
                    if !(ctx.defined)(pn(i)) {
                        w(format!("{name}: Eingang {i} offen – CMOS-Eingänge nie offen lassen (an GND oder VCC legen)."));
                    } else if vs > 1.5 && vi > 0.3 * vs && vi < 0.7 * vs {
                        w(format!("{name}: {i} = {} liegt im verbotenen Bereich zwischen 30 % und 70 % von VCC.", fmt_v(vi)));
                    } else if vi > vs + 0.5 {
                        w(format!("{name}: {i} = {} über VCC – die Schutzdioden leiten.", fmt_v(vi)));
                    }
                }
                let yo = d(out, "GND");
                let target = if high { vs } else { 0.0 };
                let ma = (target - yo) / HC_RO * 1000.0;
                if ma.abs() > 25.0 {
                    w(format!("{name}: Ausgang {out} liefert {:.0} mA – höchstens 25 mA (Vorwiderstand?).", ma.abs()));
                }
            }
            st.status = if vs < 2.0 { format!("keine Versorgung (VCC {} – 2–6 V)", fmt_v(vs)) } else if outs.is_empty() { format!("versorgt mit {}", fmt_v(vs)) } else { outs.join(" ") };
            if vs > 7.0 {
                st.destroyed = true;
                w(format!("{name}: {} Versorgung – 74HC verträgt höchstens 7 V.", fmt_v(vs)));
            } else if vs > 6.0 {
                w(format!("{name}: {} Versorgung – über 6 V.", fmt_v(vs)));
            }
            if vs < -0.3 {
                w(format!("{name}: Versorgung verpolt (Pin 14 VCC, Pin 7 GND)."));
            }
        }
        ExtPart::Timer555 => {
            let vs = d("VCC", "GND");
            st.volts = vs;
            let vo = d("OUT", "GND");
            st.status = if !stt.pw {
                format!("keine Versorgung (VCC {} – 4,5–16 V)", fmt_v(vs))
            } else {
                format!("Ausgang {} · {} · Pin 6 {} · Pin 2 {}", if stt.latch { "HIGH" } else { "LOW" }, fmt_v(vo), fmt_v(d("THR", "GND")), fmt_v(d("TRIG", "GND")))
            };
            if stt.pw && !(ctx.defined)(pn("RESET")) {
                w(format!("{name}: RESET (Pin 4) offen – an VCC anschließen, sonst setzt der Timer zufällig zurück."));
            }
            if stt.pw && !(ctx.defined)(pn("THR")) && !(ctx.defined)(pn("TRIG")) {
                w(format!("{name}: Pin 2 und 6 offen – ohne Kondensator schwingt der Timer nicht."));
            }
            let io = if stt.latch { (vs - NE555_DROP - vo) / NE555_RO } else { (NE555_LOW - vo) / NE555_RO };
            st.ma = io * 1000.0;
            if io.abs() > 0.2 {
                w(format!("{name}: Ausgang liefert {:.0} mA – höchstens 200 mA.", io.abs() * 1000.0));
            }
            if vs > 16.0 {
                st.destroyed = true;
                w(format!("{name}: {} Versorgung – NE555 höchstens 16 V.", fmt_v(vs)));
            }
            if ctx.dt.is_none() && stt.pw && (ctx.defined)(pn("THR")) {
                st.status.push_str(" · (Gleichstrom – zum Schwingen Simulation starten)");
            }
        }
        ExtPart::SevenSeg { color } => {
            let lp = led_params(*color);
            let mut lit = 0u8;
            let mut total = 0.0;
            for (k, seg) in SEGMENTS.iter().enumerate() {
                let ma = seg_ma(ctx, pn(seg), p.id, k as u8, lp.rs);
                let g = glow_of(ma);
                total += ma.max(0.0);
                if g > 0.0 {
                    st.lamps.push((seg.to_string(), g));
                    if k < 7 {
                        lit |= 1 << k;
                    }
                }
                if ma > LED_BURN_MA {
                    st.destroyed = true;
                    w(format!("{name}: Segment {seg} mit {:.0} mA – brennt durch, jedes Segment braucht einen Vorwiderstand.", ma));
                } else if ma > LED_MAX_MA * 1.25 {
                    w(format!("{name}: Segment {seg} {:.0} mA – zu viel Strom.", ma));
                }
            }
            st.ma = total;
            st.status = if lit == 0 && st.lamps.is_empty() {
                "aus".into()
            } else {
                match seven_seg_digit(lit) {
                    Some(c) => format!("zeigt „{c}“ · {}", fmt_ma(total)),
                    None => format!("{} Segmente an · {}", st.lamps.len(), fmt_ma(total)),
                }
            };
            if let Some(c) = seven_seg_digit(lit).filter(|_| lit != 0) {
                st.reading = Some(c.to_string());
            }
        }
        ExtPart::RgbLed => {
            let mut parts = vec![];
            for (key, (pin, c)) in [("R", LedColor::Red), ("G", LedColor::Green), ("B", LedColor::Blue)].iter().enumerate() {
                let ma = seg_ma(ctx, pn(pin), p.id, key as u8, led_params(*c).rs);
                let g = glow_of(ma);
                if g > 0.0 {
                    st.lamps.push((pin.to_string(), g));
                    parts.push(format!("{pin} {}", fmt_ma(ma)));
                }
                st.ma += ma.max(0.0);
                if ma > LED_BURN_MA {
                    st.destroyed = true;
                    w(format!("{name}: {pin} {:.0} mA – brennt durch, Vorwiderstand fehlt.", ma));
                } else if ma > LED_MAX_MA * 1.25 {
                    w(format!("{name}: {pin} {:.0} mA – zu viel Strom.", ma));
                }
            }
            st.status = if parts.is_empty() { "aus".into() } else { format!("leuchtet · {}", parts.join(" · ")) };
        }
        ExtPart::Relay => {
            let vc = d("A1", "A2");
            let i = match ctx.dt {
                Some(dt) => {
                    let (g, i0) = coil_companion(SRD_05VDC.l, SRD_05VDC.r, stt.il, dt);
                    g * vc + i0
                }
                None => vc / SRD_05VDC.r,
            };
            st.volts = vc;
            st.ma = i * 1000.0;
            st.mw = (vc * i).abs() * 1000.0;
            st.status = format!("{} · Spule {} · {}", if stt.latch { "angezogen (COM–NO)" } else { "abgefallen (COM–NC)" }, fmt_v(vc.abs()), fmt_ma(st.ma.abs()));
            if vc.abs() > 7.5 {
                w(format!("{name}: {} an der 5-V-Spule – über 150 % der Nennspannung.", fmt_v(vc.abs())));
            } else if vc.abs() > 1.0 && !stt.latch && ctx.dt.is_none() {
                w(format!("{name}: Spule mit {} – unter der Anzugsspannung 3,75 V.", fmt_v(vc.abs())));
            }
            let ic = d("COM", if stt.latch { "NO" } else { "NC" }).abs() / CONTACT_R;
            if ic > 10.0 {
                w(format!("{name}: {:.1} A über den Kontakt – höchstens 10 A.", ic).replace('.', ","));
            }
        }
        ExtPart::Inductor { henry, ohms } => {
            let vl = d("1", "2");
            let i = match ctx.dt {
                Some(dt) => {
                    let (g, i0) = coil_companion(*henry, *ohms, stt.il, dt);
                    g * vl + i0
                }
                None => vl / ohms.max(1e-3),
            };
            st.volts = vl;
            st.ma = i * 1000.0;
            st.mw = i * i * ohms * 1000.0;
            st.status = format!("{} · {} · Energie {:.3} mJ", fmt_ma(st.ma.abs()), fmt_v(vl.abs()), 0.5 * henry * i * i * 1000.0).replace("0.", "0,");
        }
        ExtPart::Motor => {
            let vm = d("+", "-");
            let m = MOTOR_130;
            let (i, omega) = match ctx.dt {
                Some(dt) => {
                    let (g, ve) = motor_norton(&m, stt.omega, dt);
                    (g * (vm - ve), motor_omega(&m, stt.omega, vm, dt))
                }
                None => {
                    let i = vm / m.r_steady();
                    (i, m.k * i / m.b)
                }
            };
            st.volts = vm;
            st.ma = i * 1000.0;
            st.mw = (vm * i).abs() * 1000.0;
            let rpm = omega * 60.0 / std::f64::consts::TAU;
            st.reading = Some(format!("{:.0} U/min", rpm.abs()));
            st.status = if rpm.abs() < 30.0 {
                format!("steht · {}", fmt_ma(st.ma.abs()))
            } else {
                format!("{} · {:.0} U/min · {}", if rpm > 0.0 { "dreht rechts" } else { "dreht links" }, rpm.abs(), fmt_ma(st.ma.abs()))
            };
            if vm.abs() > 7.5 {
                w(format!("{name}: {} – der 3–6-V-Motor überdreht und wird heiß.", fmt_v(vm.abs())));
            }
        }
        ExtPart::Buzzer { active } => {
            let vb = d("+", "-");
            st.volts = vb;
            if *active {
                let ma = seg_ma(ctx, pn("+"), p.id, 0, BUZZER_R);
                st.ma = ma;
                st.mw = vb * ma;
                st.glow = if ma > 5.0 { ((ma / 25.0) as f32).clamp(0.2, 1.0) } else { 0.0 };
                st.status = if ma > 5.0 { format!("piept (≈ 2,3 kHz) · {}", fmt_ma(ma)) } else if vb < -0.5 { "still – falsch gepolt (+ an das lange Bein)".into() } else { "still".into() };
                if vb > 7.0 {
                    w(format!("{name}: {} – Nennspannung 5 V.", fmt_v(vb)));
                }
            } else {
                st.ma = vb / PASSIVE_R * 1000.0;
                st.mw = vb * vb / PASSIVE_R * 1000.0;
                let tone = if stt.crossings.len() >= 3 {
                    let n = stt.crossings.len() - 1;
                    let span = stt.crossings[n] - stt.crossings[0];
                    (span > 0.0).then(|| n as f64 / span)
                } else {
                    None
                };
                match tone {
                    Some(f) if ctx.dt.is_some() && ctx.t - stt.crossings.last().copied().unwrap_or(0.0) < 0.05 => {
                        st.glow = 1.0;
                        st.status = format!("Ton ≈ {}", hertz_text(f.round()));
                        st.reading = Some(hertz_text(f.round()));
                    }
                    _ => {
                        st.status = if vb.abs() > 0.5 { format!("klickt nur – braucht ein Wechselsignal · {}", fmt_ma(st.ma.abs())) } else { "still".into() };
                    }
                }
                if st.mw > 500.0 {
                    w(format!("{name}: {:.0} mW Gleichstrom durch die Spule – mit Vorwiderstand oder Wechselsignal betreiben.", st.mw));
                }
            }
        }
        ExtPart::Ldr { lux } => {
            let r = ldr_ohms(*lux);
            st.volts = d("1", "2");
            st.ma = st.volts / r * 1000.0;
            st.mw = st.volts * st.volts / r * 1000.0;
            st.status = format!("{} bei {} lx · {}", ohm_text(r), num(*lux), fmt_v(st.volts.abs()));
            if st.mw > 100.0 {
                w(format!("{name}: {:.0} mW – Fotowiderstände vertragen ≈ 100 mW.", st.mw));
            }
        }
        ExtPart::Ntc { celsius } => {
            let r = ntc_ohms(*celsius);
            st.volts = d("1", "2");
            st.ma = st.volts / r * 1000.0;
            st.mw = st.volts * st.volts / r * 1000.0;
            st.status = format!("{} bei {} °C · {}", ohm_text(r), num(*celsius), fmt_v(st.volts.abs()));
            if st.mw > 10.0 {
                w(format!("{name}: {:.0} mW Eigenerwärmung – die Temperaturmessung wird verfälscht (Messstrom kleiner wählen).", st.mw));
            }
        }
        ExtPart::Fuse { amps } => {
            let r = if stt.latch { FUSE_TRIPPED_R } else { fuse_r(*amps) };
            st.volts = d("1", "2");
            st.ma = st.volts / r * 1000.0;
            st.mw = st.volts * st.volts / r * 1000.0;
            st.status = if stt.latch { format!("ausgelöst (hochohmig) · {}", fmt_ma(st.ma.abs())) } else { format!("leitet · {}", fmt_ma(st.ma.abs())) };
            if stt.latch {
                st.damaged = true;
                w(format!("{name}: Sicherung hat ausgelöst – Überstrom (> {} A). Ursache beheben und Versorgung kurz trennen.", num(2.0 * amps)));
            }
        }
        ExtPart::FunctionGen { gen } => {
            let vo = d("OUT", "COM");
            st.volts = vo;
            st.ma = (gen.volts(ctx.t) - vo) / GEN_R * 1000.0;
            st.status = if gen.on { format!("{} {} · {} Vss · Offset {}", gen.wave.name(), hertz_text(gen.freq), num(2.0 * gen.amp), fmt_v(gen.offset)) } else { "aus".into() };
            st.reading = Some(if gen.on { hertz_text(gen.freq) } else { "OFF".into() });
        }
        ExtPart::Scope { scope } => {
            let v1 = d("CH1", "GND");
            let v2 = d("CH2", "GND");
            st.volts = v1;
            let span = scope.time_div * 10.0;
            let tr = ctx.traces.and_then(|m| m.get(&p.id));
            let m1 = tr.and_then(|tr| tr.t.last().and_then(|t1| tr.measure(0, t1 - span, *t1)));
            st.status = match m1 {
                Some(m) if ctx.dt.is_some() => {
                    let f = m.freq.map(|f| format!(" · {}", hertz_text((f * 10.0).round() / 10.0))).unwrap_or_default();
                    format!("CH1 {} Vss · Mittel {}{f}", num(m.vpp()), fmt_v(m.mean))
                }
                _ => format!("CH1 {} · CH2 {} (Gleichstrom – zum Aufzeichnen Simulation starten)", fmt_v(v1), fmt_v(v2)),
            };
            if !(ctx.defined)(pn("GND")) {
                w(format!("{name}: Masseklemme nicht angeschlossen – das Oszilloskop misst gegen nichts."));
            }
        }
    }
    st
}

/// Output current of op-amp k (0, 1) into its OUT pin, from the device equation.
fn opamp_out_current(view: &View, pins: &[usize], e: &ExtPart, k: usize) -> f64 {
    let pn = |name: &str| pin_of(e, pins, name);
    let (ip, im, out) = if k == 0 { ("IN1+", "IN1-", "OUT1") } else { ("IN2+", "IN2-", "OUT2") };
    let v = [view.at(pn(ip)), view.at(pn(im)), view.at(pn(out)), view.at(pn("VCC")), view.at(pn("GND"))];
    opamp_eval(&LM358, v, opamp_x(&LM358, v)).i[2]
}

/// Whether the part drives the circuit (counts as a source for "Ω in a live circuit").
pub fn is_source(e: &ExtPart) -> bool {
    matches!(e, ExtPart::FunctionGen { gen } if gen.on)
}

/// Shortest time constant worth resolving with time steps, s (None: nothing dynamic).
pub fn time_scale(e: &ExtPart) -> Option<f64> {
    match e {
        ExtPart::FunctionGen { gen } if gen.on => Some(1.0 / (gen.freq * 50.0)),
        ExtPart::Scope { scope } => Some(scope.time_div / 50.0),
        ExtPart::Timer555 => Some(1e-4),
        ExtPart::Relay => Some(5e-4),
        ExtPart::Inductor { henry, ohms } => Some((henry / ohms.max(1.0)) / 20.0),
        ExtPart::Motor => Some(2e-3),
        ExtPart::Logic { .. } => Some(1e-4),
        ExtPart::Buzzer { active: false } => Some(5e-5),
        ExtPart::Regulator { .. } => Some(1e-2),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coil_companion_is_backward_euler() {
        // L = 1 H, R = 1 Ω, 1 V step from 0: i(dt) = dt/(1+dt)
        let (g, i0) = coil_companion(1.0, 1.0, 0.0, 0.1);
        assert!((g * 1.0 + i0 - 0.1 / 1.1).abs() < 1e-15);
        let (g, i0) = coil_companion(1.0, 1.0, 0.5, 0.1);
        assert!((g * 0.0 + i0 - 0.5 / 1.1).abs() < 1e-15);
    }

    #[test]
    fn motor_steps_reach_the_dc_speed() {
        let m = MOTOR_130;
        let mut w = 0.0;
        for _ in 0..20_000 {
            w = motor_omega(&m, w, 3.0, 1e-4);
        }
        let i = 3.0 / m.r_steady();
        assert!((w - m.k * i / m.b).abs() < 1e-6 * w, "{w}");
        // current at the end of a step agrees with the implicit speed
        let (g, ve) = motor_norton(&m, w, 1e-4);
        let w2 = motor_omega(&m, w, 3.0, 1e-4);
        let i_step = g * (3.0 - ve);
        assert!((i_step - (3.0 - m.k * w2) / m.r).abs() < 1e-12);
    }

    #[test]
    fn square_window_between_rising_edges() {
        // 1 kHz square, 25 % duty, window from one rising edge to the next but one
        let mut t = Trace::default();
        for k in 0..=2000 {
            let s = k as f64 * 1e-6;
            let v = if (s * 1000.0 + 1e-9).fract() < 0.25 { 5.0 } else { 0.0 };
            t.push(s, v, 0.0);
        }
        let m = t.measure(0, 0.0, 0.002).unwrap();
        assert!((m.freq.unwrap() - 1000.0).abs() < 1e-6, "{:?}", m.freq);
        assert!((m.duty.unwrap() - 0.25).abs() < 2e-3, "{:?}", m.duty);
    }

    #[test]
    fn trace_measurements() {
        let mut t = Trace::default();
        for k in 0..=10_000 {
            let s = k as f64 * 1e-5;
            let v = if (s * 100.0).fract() < 0.25 { 5.0 } else { 0.0 };
            t.push(s, v, (std::f64::consts::TAU * 50.0 * s).sin());
        }
        let m = t.measure(0, 0.0, 0.1).unwrap();
        assert!((m.freq.unwrap() - 100.0).abs() < 0.1);
        assert!((m.duty.unwrap() - 0.25).abs() < 0.01);
        assert!((m.vpp() - 5.0).abs() < 1e-12);
        let s = t.measure(1, 0.0, 0.1).unwrap();
        assert!((s.rms - 1.0 / 2f64.sqrt()).abs() < 1e-4);
        assert!(s.mean.abs() < 1e-4);
        assert!((s.freq.unwrap() - 50.0).abs() < 0.05);
        assert!(t.trigger(2.5, 0.01).is_some());
    }

    #[test]
    fn relay_hysteresis() {
        assert!(!relay_want(0.04, false));
        assert!(relay_want(0.06, false));
        assert!(relay_want(0.02, true));
        assert!(!relay_want(0.005, true));
    }
}
