//! Device equations of the breadboard simulator with their derivatives for Newton–Raphson.
//!
//! Every multi-terminal device reports the current flowing *into* each terminal and the
//! Jacobian of those currents with respect to the terminal voltages, evaluated at a
//! linearisation point. The sum of the currents into a device is always zero, so a device
//! never injects charge into its circuit (every isolated cluster stays at zero net current).
//!
//! * bipolar transistors: Ebers–Moll transport model (SPICE Gummel–Poon without high-level
//!   injection and Early effect), NPN and PNP;
//! * MOSFETs: square law with a smooth (softplus) gate overdrive, which also gives the
//!   exponential subthreshold region, and channel-length modulation; symmetric in D/S;
//! * operational amplifier: open-loop gain A, output limited smoothly (tanh) to the swing of
//!   its supply, output resistance; the output current is drawn from V+ while sourcing and
//!   returned to V− while sinking;
//! * linear regulator: output = min(Vreg, Vin − dropout), clamped at ground, smooth minimum;
//!   input current equals output current (plus quiescent current, stamped separately).

use super::breadboard::VT;
use serde::{Deserialize, Serialize};

/// Terminal currents (into the device) and Jacobian d I_x / d V_y.
#[derive(Clone, Debug, PartialEq)]
pub struct Eval {
    pub i: Vec<f64>,
    pub j: Vec<Vec<f64>>,
}

impl Eval {
    fn zero(n: usize) -> Eval {
        Eval { i: vec![0.0; n], j: vec![vec![0.0; n]; n] }
    }
}

fn safe_exp(x: f64) -> f64 {
    // linear continuation above 80 keeps Newton finite without changing the solution region
    if x > 80.0 {
        80f64.exp() * (1.0 + x - 80.0)
    } else {
        x.exp()
    }
}

fn safe_exp_d(x: f64) -> f64 {
    if x > 80.0 {
        80f64.exp()
    } else {
        x.exp()
    }
}

// ------------------------------------------------------------------ bipolar transistor

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BjtType {
    /// NPN small signal, TO-92, pins C B E
    #[default]
    Bc547,
    /// PNP small signal, TO-92, pins C B E
    Bc557,
    /// NPN switching, PN2222A in TO-92, pins E B C
    N2222,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BjtParams {
    /// +1 NPN, −1 PNP
    pub sign: f64,
    pub is: f64,
    pub bf: f64,
    pub br: f64,
    /// collector current limit, A
    pub ic_max: f64,
    /// power limit, W
    pub p_max: f64,
    /// collector–emitter breakdown, V
    pub vceo: f64,
}

impl BjtType {
    pub const ALL: [BjtType; 3] = [BjtType::Bc547, BjtType::Bc557, BjtType::N2222];
    pub fn name(self) -> &'static str {
        match self {
            BjtType::Bc547 => "BC547B (NPN)",
            BjtType::Bc557 => "BC557B (PNP)",
            BjtType::N2222 => "PN2222A (NPN)",
        }
    }
    /// Pins from left to right looking at the flat side.
    pub fn pins(self) -> [&'static str; 3] {
        match self {
            BjtType::Bc547 | BjtType::Bc557 => ["C", "B", "E"],
            BjtType::N2222 => ["E", "B", "C"],
        }
    }
    pub fn params(self) -> BjtParams {
        match self {
            BjtType::Bc547 => BjtParams { sign: 1.0, is: 1.8e-14, bf: 330.0, br: 8.0, ic_max: 0.1, p_max: 0.5, vceo: 45.0 },
            BjtType::Bc557 => BjtParams { sign: -1.0, is: 1.0e-14, bf: 300.0, br: 8.0, ic_max: 0.1, p_max: 0.5, vceo: 45.0 },
            BjtType::N2222 => BjtParams { sign: 1.0, is: 14.34e-15, bf: 255.9, br: 6.092, ic_max: 0.6, p_max: 0.625, vceo: 40.0 },
        }
    }
}

/// Collector, base and emitter current (into the device) for junction voltages
/// vbe = vb − ve, vbc = vb − vc of an NPN (for a PNP pass the negated voltages and negate
/// the currents).
pub fn ebers_moll(p: &BjtParams, vbe: f64, vbc: f64) -> (f64, f64, f64) {
    let ef = safe_exp(vbe / VT);
    let er = safe_exp(vbc / VT);
    let ict = p.is * (ef - er);
    let ibe = p.is / p.bf * (ef - 1.0);
    let ibc = p.is / p.br * (er - 1.0);
    let ic = ict - ibc;
    let ib = ibe + ibc;
    (ic, ib, -(ic + ib))
}

/// Terminals [C, B, E]; linearised at the given (limited) junction voltages of the device's
/// own polarity (for a PNP: veb and vcb).
pub fn bjt_eval(p: &BjtParams, vbe: f64, vbc: f64) -> Eval {
    let s = p.sign;
    let gf = p.is / VT * safe_exp_d(vbe / VT);
    let gr = p.is / VT * safe_exp_d(vbc / VT);
    let (ic, ib, ie) = ebers_moll(p, vbe, vbc);
    // derivatives with respect to vbe and vbc (of the device's own polarity)
    let dic = (gf, -gr - gr / p.br);
    let dib = (gf / p.bf, gr / p.br);
    let die = (-(dic.0 + dib.0), -(dic.1 + dib.1));
    // terminal voltages: vbe' = s (vb − ve), vbc' = s (vb − vc); currents: s · I'
    // d(s·I')/dv_x = s · (dI'/dvbe' · s·dvbe/dv_x + …) = dI'/dvbe' · dvbe/dv_x + …
    let row = |d: (f64, f64)| -> Vec<f64> {
        // columns C, B, E
        vec![-d.1, d.0 + d.1, -d.0]
    };
    Eval { i: vec![s * ic, s * ib, s * ie], j: vec![row(dic), row(dib), row(die)] }
}

// ------------------------------------------------------------------ MOSFET

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MosType {
    /// N-channel small signal, TO-92, pins S G D
    #[default]
    N2n7000,
    /// N-channel logic level power MOSFET, TO-220, pins G D S
    Irlz44n,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MosParams {
    pub vth: f64,
    /// transconductance parameter K in I = K·(Vgs − Vth)², A/V²
    pub k: f64,
    pub lambda: f64,
    /// softplus width (subthreshold slope n·Vt)
    pub ns: f64,
    pub id_max: f64,
    pub p_max: f64,
    pub vgs_max: f64,
    pub vds_max: f64,
}

impl MosType {
    pub const ALL: [MosType; 2] = [MosType::N2n7000, MosType::Irlz44n];
    pub fn name(self) -> &'static str {
        match self {
            MosType::N2n7000 => "2N7000 (N-Kanal)",
            MosType::Irlz44n => "IRLZ44N (N-Kanal, Logikpegel)",
        }
    }
    pub fn pins(self) -> [&'static str; 3] {
        match self {
            MosType::N2n7000 => ["S", "G", "D"],
            MosType::Irlz44n => ["G", "D", "S"],
        }
    }
    pub fn params(self) -> MosParams {
        match self {
            // R_DS(on) 5 Ω at Vgs = 10 V
            MosType::N2n7000 => MosParams { vth: 2.1, k: 1.0 / (2.0 * 5.0 * 7.9), lambda: 0.02, ns: 1.6 * VT, id_max: 0.2, p_max: 0.4, vgs_max: 20.0, vds_max: 60.0 },
            // R_DS(on) 22 mΩ at Vgs = 5 V
            MosType::Irlz44n => MosParams { vth: 1.5, k: 1.0 / (2.0 * 0.022 * 3.5), lambda: 0.01, ns: 1.6 * VT, id_max: 47.0, p_max: 3.8, vgs_max: 16.0, vds_max: 55.0 },
        }
    }
}

/// Softplus overdrive: smooth max(vgs − vth, 0).
fn overdrive(p: &MosParams, vgs: f64) -> (f64, f64) {
    let x = (vgs - p.vth) / p.ns;
    if x > 40.0 {
        (vgs - p.vth, 1.0)
    } else {
        let e = x.exp();
        (p.ns * (1.0 + e).ln(), e / (1.0 + e))
    }
}

/// Drain current for vds ≥ 0 and its derivatives (d/dvgs, d/dvds).
fn mos_forward(p: &MosParams, vgs: f64, vds: f64) -> (f64, f64, f64) {
    let (vov, dvov) = overdrive(p, vgs);
    let cl = 1.0 + p.lambda * vds;
    if vds < vov {
        let core = 2.0 * vov * vds - vds * vds;
        let id = p.k * core * cl;
        (id, p.k * 2.0 * vds * dvov * cl, p.k * ((2.0 * vov - 2.0 * vds) * cl + core * p.lambda))
    } else {
        let core = vov * vov;
        (p.k * core * cl, p.k * 2.0 * vov * dvov * cl, p.k * core * p.lambda)
    }
}

/// Drain current (into D) of an N-channel MOSFET; terminals [D, G, S].
pub fn mos_eval(p: &MosParams, vd: f64, vg: f64, vs: f64) -> Eval {
    let mut e = Eval::zero(3);
    if vd >= vs {
        let (id, gm, gds) = mos_forward(p, vg - vs, vd - vs);
        e.i = vec![id, 0.0, -id];
        // dId/dvd = gds, dId/dvg = gm, dId/dvs = −gm − gds
        e.j[0] = vec![gds, gm, -gm - gds];
        e.j[2] = vec![-gds, -gm, gm + gds];
    } else {
        // reversed: the drain acts as source
        let (id, gm, gds) = mos_forward(p, vg - vd, vs - vd);
        // current flows S → D inside, i.e. into S
        e.i = vec![-id, 0.0, id];
        // dI_S/dvs = gds, dI_S/dvg = gm, dI_S/dvd = −gm − gds
        e.j[2] = vec![-gm - gds, gm, gds];
        e.j[0] = vec![gm + gds, -gm, -gds];
    }
    e
}

// ------------------------------------------------------------------ operational amplifier

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OpAmpParams {
    pub gain: f64,
    pub ro: f64,
    /// output swing below V+ and above V−
    pub drop_hi: f64,
    pub drop_lo: f64,
    /// current where the supply split of the output current changes (A)
    pub i0: f64,
    /// output short-circuit current (A)
    pub i_short: f64,
}

/// LM358: 100 dB gain, output swings to ground (single supply), 1.5 V below V+.
pub const LM358: OpAmpParams = OpAmpParams { gain: 1e5, ro: 50.0, drop_hi: 1.5, drop_lo: 0.005, i0: 1e-4, i_short: 0.04 };

/// Terminals [IN+, IN−, OUT, V+, V−]; `x_lim` is the limited argument of the tanh
/// (A · vd / half swing) used as linearisation point.
pub fn opamp_eval(p: &OpAmpParams, v: [f64; 5], x_lim: f64) -> Eval {
    let [_, _, vo, vcc, vee] = v;
    let hi = vcc - p.drop_hi;
    let lo = vee + p.drop_lo;
    let vh = ((hi - lo) / 2.0).max(1e-3);
    let mid = (hi + lo) / 2.0;
    // linearise at vd = x_lim · vh / A
    let x = x_lim;
    let t = x.tanh();
    let sech2 = 1.0 - t * t;
    let vt = mid + vh * t;
    // dVt/dvd = A·sech², dVt/dhi = ½ + ½(t − x·sech²), dVt/dlo = ½ − ½(t − x·sech²)
    let dvd = p.gain * sech2;
    let q = t - x * sech2;
    let (dhi, dlo) = if (hi - lo) / 2.0 > 1e-3 { (0.5 + 0.5 * q, 0.5 - 0.5 * q) } else { (0.5, 0.5) };
    let vd_lin = x * vh / p.gain;
    // Vt(v) ≈ vt + dvd·(vd − vd_lin) + dhi·(vcc − vcc0) + dlo·(vee − vee0): the linear terms
    // are carried by the Jacobian, so the current is evaluated at the actual voltages below.
    // output current into OUT, limited smoothly to the short-circuit current
    let raw = (vo - vt) / p.ro;
    let th = (raw / p.i_short).tanh();
    let io = p.i_short * th;
    let k = (1.0 - th * th) / p.ro;
    // d io / d v[...]
    let d_in = [-dvd * k, dvd * k, k, -dhi * k, -dlo * k];
    // supply split: sourcing (io < 0) comes from V+, sinking goes to V−
    let z = io / p.i0;
    let s = 0.5 * (1.0 - z.tanh()); // 1 when sourcing
    let ds = -0.5 * (1.0 - z.tanh() * z.tanh()) / p.i0;
    // I_vcc = −io·s, I_vee = −io·(1 − s)
    let gv = s + io * ds;
    let ge = (1.0 - s) - io * ds;
    let mut e = Eval::zero(5);
    e.i = vec![0.0, 0.0, io, -io * s, -io * (1.0 - s)];
    e.j[2] = d_in.to_vec();
    e.j[3] = d_in.iter().map(|d| -gv * d).collect();
    e.j[4] = d_in.iter().map(|d| -ge * d).collect();
    let _ = vd_lin;
    e
}

/// The tanh argument for the actual input voltages.
pub fn opamp_x(p: &OpAmpParams, v: [f64; 5]) -> f64 {
    let hi = v[3] - p.drop_hi;
    let lo = v[4] + p.drop_lo;
    let vh = ((hi - lo) / 2.0).max(1e-3);
    p.gain * (v[0] - v[1]) / vh
}

/// Limits the change of the tanh argument. Deep in saturation on the same side the new
/// value is taken as it is; otherwise the argument moves by at most 1 per iteration, so
/// the linearisation never jumps from one rail's flat tanh tail to the other's (which
/// makes Newton swing between the rails for ever).
pub fn opamp_limit(x_new: f64, x_old: f64) -> f64 {
    if (x_new - x_old).abs() <= 1.0 || (x_new.signum() == x_old.signum() && x_old.abs() >= 3.0 && x_new.abs() >= 3.0) {
        x_new
    } else {
        x_old + (x_new - x_old).clamp(-1.0, 1.0)
    }
}

#[cfg(test)]
mod limit_tests {
    use super::opamp_limit;

    #[test]
    fn opamp_limit_steps() {
        assert_eq!(opamp_limit(0.4, 0.0), 0.4);
        assert_eq!(opamp_limit(1e4, 0.0), 1.0);
        assert_eq!(opamp_limit(1e4, 3.5), 1e4);
        assert_eq!(opamp_limit(-2000.0, 3.0), 2.0);
        assert_eq!(opamp_limit(2.5, 3.0), 2.5);
    }
}

// ------------------------------------------------------------------ linear regulators

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum RegType {
    /// 5 V, TO-220, pins IN GND OUT
    #[default]
    L7805,
    /// 3.3 V low dropout, pins GND OUT IN
    Ams1117,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RegParams {
    pub vout: f64,
    pub dropout: f64,
    pub ro: f64,
    pub iq: f64,
    pub vin_max: f64,
    pub i_max: f64,
    /// junction-to-ambient without heat sink, K/W
    pub rth: f64,
}

impl RegType {
    pub const ALL: [RegType; 2] = [RegType::L7805, RegType::Ams1117];
    pub fn name(self) -> &'static str {
        match self {
            RegType::L7805 => "L7805 (5 V)",
            RegType::Ams1117 => "AMS1117-3.3 (3,3 V)",
        }
    }
    pub fn pins(self) -> [&'static str; 3] {
        match self {
            RegType::L7805 => ["IN", "GND", "OUT"],
            RegType::Ams1117 => ["GND", "OUT", "IN"],
        }
    }
    pub fn params(self) -> RegParams {
        match self {
            RegType::L7805 => RegParams { vout: 5.0, dropout: 2.0, ro: 0.02, iq: 0.005, vin_max: 35.0, i_max: 1.5, rth: 65.0 },
            RegType::Ams1117 => RegParams { vout: 3.3, dropout: 1.1, ro: 0.02, iq: 0.005, vin_max: 15.0, i_max: 1.0, rth: 90.0 },
        }
    }
}

const SOFT: f64 = 0.005;

/// Smooth minimum and its partial derivatives.
pub fn softmin(a: f64, b: f64) -> (f64, f64, f64) {
    let d = (a - b) / 2.0;
    let r = (d * d + SOFT * SOFT).sqrt();
    ((a + b) / 2.0 - r, 0.5 - d / (2.0 * r), 0.5 + d / (2.0 * r))
}

/// Terminals [IN, GND, OUT]; `on` false: thermal shutdown (output off). The pass transistor
/// only sources current: an unpowered regulator lets its output float instead of shorting it.
pub fn reg_eval(p: &RegParams, v: [f64; 3], on: bool) -> Eval {
    let [vin, vg, vo] = v;
    let mut e = Eval::zero(3);
    if !on {
        return e;
    }
    // target = vg + max(min(vout, vin − vg − dropout), 0) (both smooth)
    let (m, _, dmb) = softmin(p.vout, vin - vg - p.dropout);
    // smooth max(m, 0) = −softmin(−m, 0)
    let (nm, dn, _) = softmin(-m, 0.0);
    let w = -nm;
    let target = vg + w;
    let dt_in = dn * dmb;
    let dt_g = 1.0 - dn * dmb;
    // sourced current s = smooth max((target − vo)/ro, 0)
    let x = (target - vo) / p.ro;
    let r = (x * x + REG_EPS * REG_EPS).sqrt();
    let s = 0.5 * (x + r);
    let ds = 0.5 * (1.0 + x / r);
    let dx = [dt_in / p.ro, dt_g / p.ro, -1.0 / p.ro];
    e.i = vec![s, 0.0, -s];
    e.j[0] = dx.iter().map(|d| ds * d).collect();
    e.j[2] = dx.iter().map(|d| -ds * d).collect();
    e
}

/// Smoothing current of the regulator's source-only output, A.
pub const REG_EPS: f64 = 1e-5;

// ------------------------------------------------------------------ sensors

/// GL5528 photoresistor: about 10 kΩ at 10 lx, γ = 0.7, 1 MΩ in the dark.
pub fn ldr_ohms(lux: f64) -> f64 {
    if lux <= 0.0 {
        return 1e6;
    }
    (10_000.0 * (lux / 10.0).powf(-0.7)).min(1e6)
}

/// 10 kΩ NTC, B = 3950 K.
pub fn ntc_ohms(celsius: f64) -> f64 {
    let t = celsius + 273.15;
    10_000.0 * (3950.0 * (1.0 / t - 1.0 / 298.15)).exp()
}

// ------------------------------------------------------------------ Zener diodes

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ZenerType {
    #[default]
    Z5v1,
    Z3v3,
    Z12,
}

impl ZenerType {
    pub const ALL: [ZenerType; 3] = [ZenerType::Z3v3, ZenerType::Z5v1, ZenerType::Z12];
    pub fn volts(self) -> f64 {
        match self {
            ZenerType::Z3v3 => 3.3,
            ZenerType::Z5v1 => 5.1,
            ZenerType::Z12 => 12.0,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            ZenerType::Z3v3 => "BZX55C3V3",
            ZenerType::Z5v1 => "BZX55C5V1",
            ZenerType::Z12 => "BZX55C12",
        }
    }
    /// Reverse breakdown as a diode K → A: (Is, n, offset) so that 5 mA flow at the Zener
    /// voltage; the dynamic resistance n·Vt/I is about 50 Ω at 5 mA.
    pub fn breakdown(self) -> (f64, f64, f64) {
        let is: f64 = 1e-9;
        let n: f64 = 10.0;
        let off = self.volts() - n * VT * (5e-3 / is + 1.0).ln();
        (is, n, off)
    }
}

// ------------------------------------------------------------------ logic

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LogicChip {
    #[default]
    Hc00,
    Hc02,
    Hc04,
    Hc08,
    Hc32,
    Hc86,
}

impl LogicChip {
    pub const ALL: [LogicChip; 6] = [LogicChip::Hc00, LogicChip::Hc02, LogicChip::Hc04, LogicChip::Hc08, LogicChip::Hc32, LogicChip::Hc86];
    pub fn name(self) -> &'static str {
        match self {
            LogicChip::Hc00 => "74HC00 (4 × NAND)",
            LogicChip::Hc02 => "74HC02 (4 × NOR)",
            LogicChip::Hc04 => "74HC04 (6 × NICHT)",
            LogicChip::Hc08 => "74HC08 (4 × UND)",
            LogicChip::Hc32 => "74HC32 (4 × ODER)",
            LogicChip::Hc86 => "74HC86 (4 × XOR)",
        }
    }
    pub fn short(self) -> &'static str {
        match self {
            LogicChip::Hc00 => "74HC00",
            LogicChip::Hc02 => "74HC02",
            LogicChip::Hc04 => "74HC04",
            LogicChip::Hc08 => "74HC08",
            LogicChip::Hc32 => "74HC32",
            LogicChip::Hc86 => "74HC86",
        }
    }
    /// Pin names 1–14.
    pub fn pins(self) -> [&'static str; 14] {
        match self {
            LogicChip::Hc02 => ["1Y", "1A", "1B", "2Y", "2A", "2B", "GND", "3A", "3B", "3Y", "4A", "4B", "4Y", "VCC"],
            LogicChip::Hc04 => ["1A", "1Y", "2A", "2Y", "3A", "3Y", "GND", "4Y", "4A", "5Y", "5A", "6Y", "6A", "VCC"],
            _ => ["1A", "1B", "1Y", "2A", "2B", "2Y", "GND", "3Y", "3A", "3B", "4Y", "4A", "4B", "VCC"],
        }
    }
    /// Gates: (inputs, output) as pin names.
    pub fn gates(self) -> Vec<(Vec<String>, String)> {
        let n = if self == LogicChip::Hc04 { 6 } else { 4 };
        (1..=n)
            .map(|k| {
                let ins = if self == LogicChip::Hc04 { vec![format!("{k}A")] } else { vec![format!("{k}A"), format!("{k}B")] };
                (ins, format!("{k}Y"))
            })
            .collect()
    }
    pub fn logic(self, ins: &[bool]) -> bool {
        let a = ins.first().copied().unwrap_or(false);
        let b = ins.get(1).copied().unwrap_or(false);
        match self {
            LogicChip::Hc00 => !(a && b),
            LogicChip::Hc02 => !(a || b),
            LogicChip::Hc04 => !a,
            LogicChip::Hc08 => a && b,
            LogicChip::Hc32 => a || b,
            LogicChip::Hc86 => a != b,
        }
    }
}

/// 74HC output resistance (about 50 Ω at 5 V).
pub const HC_RO: f64 = 50.0;

/// NE555 pins 1–8.
pub const NE555_PINS: [&str; 8] = ["GND", "TRIG", "OUT", "RESET", "CTRL", "THR", "DIS", "VCC"];
/// LM358 pins 1–8.
pub const LM358_PINS: [&str; 8] = ["OUT1", "IN1-", "IN1+", "GND", "IN2+", "IN2-", "OUT2", "VCC"];
/// 0.56" common cathode 7-segment display, pins 1–10.
pub const SEVEN_SEG_PINS: [&str; 10] = ["e", "d", "COM", "c", "dp", "b", "a", "COM", "f", "g"];

// ------------------------------------------------------------------ waveforms

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Wave {
    #[default]
    Sine,
    Square,
    Triangle,
    Saw,
}

impl Wave {
    pub const ALL: [Wave; 4] = [Wave::Sine, Wave::Square, Wave::Triangle, Wave::Saw];
    pub fn name(self) -> &'static str {
        match self {
            Wave::Sine => "Sinus",
            Wave::Square => "Rechteck",
            Wave::Triangle => "Dreieck",
            Wave::Saw => "Sägezahn",
        }
    }
    /// Value −1 … 1 at phase t·f.
    pub fn at(self, phase: f64) -> f64 {
        let p = phase - phase.floor();
        match self {
            Wave::Sine => (std::f64::consts::TAU * p).sin(),
            Wave::Square => {
                if p < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
            Wave::Triangle => {
                if p < 0.25 {
                    4.0 * p
                } else if p < 0.75 {
                    2.0 - 4.0 * p
                } else {
                    4.0 * p - 4.0
                }
            }
            Wave::Saw => 2.0 * p - 1.0,
        }
    }
}

// ------------------------------------------------------------------ motor and relay

/// Small 3–6 V hobby motor (type 130): armature resistance, torque/back-EMF constant,
/// viscous friction and rotor inertia.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotorParams {
    pub r: f64,
    pub k: f64,
    pub b: f64,
    pub j: f64,
}

pub const MOTOR_130: MotorParams = MotorParams { r: 8.0, k: 0.0029, b: 7.0e-7, j: 5.0e-8 };

impl MotorParams {
    /// Resistance the motor shows at steady state (armature plus back-EMF).
    pub fn r_steady(&self) -> f64 {
        self.r + self.k * self.k / self.b
    }
}

/// SRD-05VDC relay: 70 Ω coil, 20 mH, pull-in 3.75 V, drop-out 0.5 V.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RelayParams {
    pub r: f64,
    pub l: f64,
    pub pull_in: f64,
    pub drop_out: f64,
}

pub const SRD_05VDC: RelayParams = RelayParams { r: 70.0, l: 0.02, pull_in: 3.75 / 70.0, drop_out: 0.5 / 70.0 };

#[cfg(test)]
mod tests {
    use super::*;

    fn numeric(f: impl Fn(&[f64]) -> Vec<f64>, v: &[f64]) -> Vec<Vec<f64>> {
        numeric_h(f, v, 1e-7)
    }

    /// Central differences with step `rel`·(1 + |v|).
    fn numeric_h(f: impl Fn(&[f64]) -> Vec<f64>, v: &[f64], rel: f64) -> Vec<Vec<f64>> {
        let base = f(v);
        let n = base.len();
        let mut j = vec![vec![0.0; v.len()]; n];
        for k in 0..v.len() {
            let mut w = v.to_vec();
            let h = rel * (1.0 + v[k].abs());
            w[k] += h;
            let up = f(&w);
            w[k] -= 2.0 * h;
            let dn = f(&w);
            for r in 0..n {
                j[r][k] = (up[r] - dn[r]) / (2.0 * h);
            }
        }
        j
    }

    fn check(a: &[Vec<f64>], b: &[Vec<f64>], tol: f64) {
        for (ra, rb) in a.iter().zip(b) {
            for (x, y) in ra.iter().zip(rb) {
                assert!((x - y).abs() <= tol * (1.0 + y.abs()), "{a:?}\n{b:?}");
            }
        }
    }

    #[test]
    fn bjt_jacobian_matches_finite_differences() {
        for t in BjtType::ALL {
            let p = t.params();
            for (vc, vb, ve) in [(5.0, 0.65, 0.0), (0.1, 0.7, 0.0), (-3.0, -0.62, 0.0), (2.0, 0.3, 0.0)] {
                let (vc, vb, ve) = (vc * p.sign, vb * p.sign, ve);
                let f = |v: &[f64]| bjt_eval(&p, p.sign * (v[1] - v[2]), p.sign * (v[1] - v[0])).i;
                let e = bjt_eval(&p, p.sign * (vb - ve), p.sign * (vb - vc));
                check(&e.j, &numeric(f, &[vc, vb, ve]), 1e-4);
                assert!(e.i.iter().sum::<f64>().abs() < 1e-15);
            }
        }
    }

    #[test]
    fn mos_jacobian_matches_finite_differences() {
        for t in MosType::ALL {
            let p = t.params();
            for v in [[5.0, 4.0, 0.0], [0.2, 4.0, 0.0], [3.0, 1.0, 0.0], [0.0, 5.0, 2.0], [1.0, 2.2, 0.0]] {
                let f = |w: &[f64]| mos_eval(&p, w[0], w[1], w[2]).i;
                let e = mos_eval(&p, v[0], v[1], v[2]);
                check(&e.j, &numeric(f, &v), 1e-4);
            }
        }
    }

    #[test]
    fn opamp_jacobian_matches_finite_differences() {
        let p = LM358;
        for v in [[1.0, 1.0, 2.0, 5.0, 0.0], [1.00001, 1.0, 2.5, 9.0, 0.0], [2.0, 1.0, 1.0, 5.0, 0.0], [0.0, 0.5, 0.2, 12.0, -12.0]] {
            let f = |w: &[f64]| {
                let a = [w[0], w[1], w[2], w[3], w[4]];
                opamp_eval(&p, a, opamp_x(&p, a)).i
            };
            let e = opamp_eval(&p, v, opamp_x(&p, v));
            check(&e.j, &numeric(f, &v), 1e-3);
            assert!(e.i.iter().sum::<f64>().abs() < 1e-12);
        }
    }

    #[test]
    fn regulator_jacobian_matches_finite_differences() {
        for t in RegType::ALL {
            let p = t.params();
            for v in [[9.0, 0.0, 5.0], [5.5, 0.0, 3.0], [1.0, 0.0, 0.5], [12.0, 1.0, 6.0]] {
                let f = |w: &[f64]| reg_eval(&p, [w[0], w[1], w[2]], true).i;
                let e = reg_eval(&p, v, true);
                // the source-only output is smoothed over REG_EPS·ro = 0.2 µV around zero
                // current (the regulating points sit there): the difference step must be
                // well below that width (1 nV; roundoff then stays near 50 A/V · 2e-16 V / 1e-9 V = 1e-5)
                check(&e.j, &numeric_h(f, &v, 1e-9), 1e-4);
            }
        }
    }

    #[test]
    fn sensor_curves() {
        assert!((ldr_ohms(10.0) - 10_000.0).abs() < 1e-9);
        assert!(ldr_ohms(1000.0) < ldr_ohms(10.0));
        assert_eq!(ldr_ohms(0.0), 1e6);
        assert!((ntc_ohms(25.0) - 10_000.0).abs() < 1e-9);
        assert!((ntc_ohms(50.0) - 3_588.0).abs() < 50.0);
    }

    #[test]
    fn logic_tables() {
        let t = |c: LogicChip| [[false, false], [false, true], [true, false], [true, true]].map(|i| c.logic(&i));
        assert_eq!(t(LogicChip::Hc00), [true, true, true, false]);
        assert_eq!(t(LogicChip::Hc02), [true, false, false, false]);
        assert_eq!(t(LogicChip::Hc08), [false, false, false, true]);
        assert_eq!(t(LogicChip::Hc32), [false, true, true, true]);
        assert_eq!(t(LogicChip::Hc86), [false, true, true, false]);
        assert!(LogicChip::Hc04.logic(&[false]));
        for c in LogicChip::ALL {
            let pins = c.pins();
            assert_eq!(pins[6], "GND");
            assert_eq!(pins[13], "VCC");
            for (ins, out) in c.gates() {
                assert!(pins.contains(&out.as_str()));
                for i in ins {
                    assert!(pins.contains(&i.as_str()));
                }
            }
        }
    }

    #[test]
    fn waves() {
        assert!((Wave::Sine.at(0.25) - 1.0).abs() < 1e-12);
        assert_eq!(Wave::Square.at(0.1), 1.0);
        assert_eq!(Wave::Square.at(0.6), -1.0);
        assert!((Wave::Triangle.at(0.5)).abs() < 1e-12);
        assert!((Wave::Saw.at(0.75) - 0.5).abs() < 1e-12);
    }
}
