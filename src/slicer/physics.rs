//! SolidWork Physics for printing (§5): models with an explicit accuracy level, their
//! assumptions and a check against an analytic solution in the tests.
//!
//! * `Level::Fast`: lumped layer cooling (one temperature per layer, convection only).
//! * `Level::Standard`: 1D transient conduction through the layer stack (explicit finite
//!   differences, one node per layer, bed at fixed temperature, convection at the top),
//!   layers added at their print times.
//! * `Level::High` / `Level::Research`: not implemented (3D transient FEM of the deposition);
//!   asking for them returns an error, never a silently cheaper result.
//!
//! Bridge sag uses Euler–Bernoulli beam theory for one strand; warping uses the thermal strain
//! between glass transition and bed. All results are engineering estimates, not certified.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Fast,
    Standard,
    High,
    Research,
}

impl Level {
    pub fn name(&self) -> &'static str {
        match self {
            Level::Fast => "Schnell (konzentriert)",
            Level::Standard => "Standard (1D-Wärmeleitung)",
            Level::High => "Hoch (3D-FEM)",
            Level::Research => "Forschung",
        }
    }
}

/// Thermal inputs of a layer stack.
#[derive(Clone, Debug)]
pub struct ThermalIn {
    /// layer heights (mm) and the time each layer takes to print (s)
    pub heights: Vec<f64>,
    pub times: Vec<f64>,
    pub t_nozzle: f64,
    pub t_bed: f64,
    pub t_ambient: f64,
    /// W/(m·K), kg/m³, J/(kg·K)
    pub k: f64,
    pub rho: f64,
    pub cp: f64,
    /// convective coefficient at the top, W/(m²·K) (part fan: ~20–100)
    pub h_conv: f64,
}

#[derive(Clone, Debug, Default)]
pub struct ThermalOut {
    /// temperature of the top surface just before each layer is deposited on it (°C);
    /// index i = surface under layer i (0 = bed)
    pub interface: Vec<f64>,
    pub level: String,
    pub assumptions: Vec<String>,
    /// time step used and its stability ratio (explicit FD)
    pub dt: f64,
}

/// Temperature history of the stack.
pub fn thermal(inp: &ThermalIn, level: Level) -> Result<ThermalOut, String> {
    let n = inp.heights.len();
    if n == 0 || inp.times.len() != n {
        return Err("Thermik: Schichthöhen und -zeiten passen nicht zusammen.".into());
    }
    if !(inp.k > 0.0 && inp.rho > 0.0 && inp.cp > 0.0 && inp.h_conv >= 0.0) {
        return Err("Thermik: Materialwerte müssen positiv sein.".into());
    }
    let mut out = ThermalOut { level: level.name().into(), ..Default::default() };
    out.assumptions = vec![
        "eindimensional: Wärme fließt nur senkrecht durch den Schichtstapel".into(),
        "Schicht wird auf einmal mit Düsentemperatur abgelegt".into(),
        format!("Konvektion oben {:.0} W/(m²·K), Umgebung {:.0} °C, Bett fest {:.0} °C", inp.h_conv, inp.t_ambient, inp.t_bed),
        "temperaturunabhängige Stoffwerte, keine Kristallisationswärme".into(),
    ];
    out.interface.push(inp.t_bed);
    match level {
        Level::High | Level::Research => Err(format!("{} ist nicht umgesetzt – „Standard“ oder „Schnell“ wählen.", level.name())),
        Level::Fast => {
            // each layer cools alone by convection: T = Ta + (T0 − Ta)·exp(−t/τ), τ = ρ c h / h_conv
            for i in 1..n {
                let h = inp.heights[i - 1] * 1e-3;
                let tau = inp.rho * inp.cp * h / inp.h_conv.max(1e-9);
                out.interface.push(inp.t_ambient + (inp.t_nozzle - inp.t_ambient) * (-inp.times[i] / tau).exp());
            }
            out.assumptions.push("schnell: keine Leitung zwischen Schichten".into());
            Ok(out)
        }
        Level::Standard => {
            let alpha = inp.k / (inp.rho * inp.cp);
            let hmin = inp.heights.iter().cloned().fold(f64::INFINITY, f64::min) * 1e-3;
            // stability: α dt / dz² ≤ 0.25 (with the convective node, margin)
            let dt = 0.25 * hmin * hmin / alpha;
            let dt = dt.min(0.5 * inp.rho * inp.cp * hmin / inp.h_conv.max(1e-9));
            out.dt = dt;
            let mut t: Vec<f64> = vec![];
            let mut z: Vec<f64> = vec![]; // node thickness (m)
            for i in 0..n {
                if i > 0 {
                    out.interface.push(*t.last().unwrap());
                }
                t.push(inp.t_nozzle);
                z.push(inp.heights[i] * 1e-3);
                let steps = (inp.times[i] / dt).ceil().max(1.0) as usize;
                let dts = inp.times[i] / steps as f64;
                let m = t.len();
                let mut nt = t.clone();
                for _ in 0..steps {
                    for j in 0..m {
                        let cap = inp.rho * inp.cp * z[j];
                        // conductance to the node below (bed for j = 0) and above
                        let below = if j == 0 { inp.k / (0.5 * z[0]) * (inp.t_bed - t[0]) } else { inp.k / (0.5 * (z[j] + z[j - 1])) * (t[j - 1] - t[j]) };
                        let above = if j + 1 < m { inp.k / (0.5 * (z[j] + z[j + 1])) * (t[j + 1] - t[j]) } else { inp.h_conv * (inp.t_ambient - t[j]) };
                        nt[j] = t[j] + dts * (below + above) / cap;
                    }
                    std::mem::swap(&mut t, &mut nt);
                }
            }
            Ok(out)
        }
    }
}

/// Mid-span sag (mm) of a bridge strand: simply supported beam under its own weight,
/// δ = 5 q L⁴ / (384 E I), q = ρ g w h, I = w h³ / 12. `e_eff` is the modulus of the strand
/// while it sets (MPa) – far below the room-temperature value; an estimate.
pub fn bridge_sag(span: f64, w: f64, h: f64, rho_g_cm3: f64, e_eff: f64) -> f64 {
    let q = rho_g_cm3 * 1e-6 * 9.81 * w * h; // N/mm (ρ in kg/mm³ · g)
    let i = w * h.powi(3) / 12.0;
    5.0 * q * span.powi(4) / (384.0 * e_eff * i)
}

/// Thermal shrink strain after setting: ε = α (Tg − T_bed) (≥ 0), and the free edge lift of
/// a part of length L as the simple bimetal estimate L² ε / (8 h_part)… reported as strain
/// and shrink length only (lift depends on adhesion, which is not modelled).
pub fn shrink(cte: f64, tg: f64, t_bed: f64, length: f64) -> (f64, f64) {
    let e = (cte * (tg - t_bed)).max(0.0);
    (e, e * length)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base(n: usize) -> ThermalIn {
        ThermalIn { heights: vec![0.2; n], times: vec![10.0; n], t_nozzle: 210.0, t_bed: 60.0, t_ambient: 25.0, k: 0.13, rho: 1240.0, cp: 1800.0, h_conv: 50.0 }
    }

    #[test]
    fn fast_level_is_the_lumped_exponential() {
        let inp = base(3);
        let o = thermal(&inp, Level::Fast).unwrap();
        let tau: f64 = 1240.0 * 1800.0 * 0.2e-3 / 50.0;
        let want = 25.0 + 185.0 * (-10.0 / tau).exp();
        assert!((o.interface[1] - want).abs() < 1e-9);
        assert!(thermal(&inp, Level::High).is_err());
    }

    #[test]
    fn standard_level_reaches_the_analytic_steady_state() {
        // a long wait on a 20-layer stack: the profile must approach the steady 1D solution
        // flux q = (Tb − Ta) / (L/k + 1/h); top T = Ta + q/h
        let mut inp = base(20);
        inp.times = vec![1.0; 21];
        inp.times[19] = 20000.0;
        inp.heights.push(0.2);
        let o = thermal(&inp, Level::Standard).unwrap();
        let got = *o.interface.last().unwrap();
        // continuum: slab of 20 layers, convection at its surface
        let l = 20.0 * 0.2e-3;
        let q = (60.0 - 25.0) / (l / 0.13 + 1.0 / 50.0);
        let surface = 25.0 + q / 50.0;
        // the node-centred network has 19.5 layers of conduction (bed half-cell to top node)
        let qn = (60.0 - 25.0) / (19.5 * 0.2e-3 / 0.13 + 1.0 / 50.0);
        assert!((got - (25.0 + qn / 50.0)).abs() < 0.01, "network {}", got);
        // discretisation error against the continuum: half a layer of conduction
        assert!((got - surface).abs() < 0.4, "{} vs {}", got, surface);
    }

    #[test]
    fn standard_interface_cools_with_wait_time() {
        let mut fast = base(10);
        fast.times = vec![2.0; 10];
        let slow = base(10);
        let a = thermal(&fast, Level::Standard).unwrap();
        let b = thermal(&slow, Level::Standard).unwrap();
        assert!(a.interface[9] > b.interface[9] + 5.0, "{} {}", a.interface[9], b.interface[9]);
        assert!(b.interface.iter().all(|t| *t >= 25.0 - 1e-6 && *t <= 210.0 + 1e-6));
    }

    #[test]
    fn beam_and_shrink_formulas() {
        // δ ∝ L⁴, 1/E, 1/h²
        let a = bridge_sag(10.0, 0.45, 0.2, 1.24, 50.0);
        assert!((bridge_sag(20.0, 0.45, 0.2, 1.24, 50.0) / a - 16.0).abs() < 1e-9);
        assert!((bridge_sag(10.0, 0.45, 0.4, 1.24, 50.0) / a - 0.25).abs() < 1e-9);
        let (e, d) = shrink(68e-6, 60.0, 25.0, 100.0);
        assert!((e - 68e-6 * 35.0).abs() < 1e-12 && (d - e * 100.0).abs() < 1e-12);
        assert_eq!(shrink(68e-6, 60.0, 70.0, 100.0).0, 0.0);
    }
}
