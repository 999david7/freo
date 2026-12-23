//! Planetary gear set as an assembly: sun, N planets and the ring gear, positioned on their
//! centre distances and turned so the teeth mesh (tooth phase from rolling the pitch circles).

use super::gears::{Internal, Spur};
use super::generators::{generate, GeneratorSpec};
use crate::model::assembly::{AsmCType, AsmConstraint, AssemblyData, Component, Placement};
use glam::DQuat;
use std::f64::consts::{PI, TAU};

#[derive(Clone, Debug, PartialEq)]
pub struct PlanetarySpec {
    pub module: f64,
    pub sun: u32,
    pub planet: u32,
    pub planets: u32,
    pub pressure_angle: f64,
    pub width: f64,
    pub sun_bore: f64,
    pub planet_bore: f64,
    /// backlash share per gear (tooth thickness off / ring space widened), mm
    pub backlash: f64,
}

impl PlanetarySpec {
    pub fn ring(&self) -> u32 {
        self.sun + 2 * self.planet
    }
    pub fn check(&self) -> Result<(), String> {
        if self.planets == 0 {
            return Err("Mindestens ein Planet.".into());
        }
        if !(self.sun + self.ring()).is_multiple_of(self.planets) {
            return Err(format!("Montagebedingung: (zs + zr)/N = {}/{} muss ganzzahlig sein.", self.sun + self.ring(), self.planets));
        }
        if (self.sun + self.planet) as f64 * (PI / self.planets as f64).sin() <= self.planet as f64 + 2.0 {
            return Err("Nachbarbedingung: die Planeten berühren sich, weniger Planeten wählen.".into());
        }
        Ok(())
    }
}

/// Turn (rad, about +Y) of the planet at position angle θ so it meshes with an unrotated sun:
/// the sun's nearest tooth at arc offset s from the contact point meets a planet tooth space at
/// arc −s (external pitch circles roll in opposite senses).
pub fn planet_turn(zs: u32, zp: u32, theta: f64) -> f64 {
    let pitch = TAU / zs as f64;
    let tooth = (theta / pitch).round() * pitch;
    theta + PI - (tooth - theta) * zs as f64 / zp as f64 - PI / zp as f64
}

/// Turn of the ring so its tooth spaces take the teeth of the planet at θ = 0 (internal
/// contact: both pitch circles move in the same sense).
pub fn ring_turn(zp: u32, zr: u32, phi0: f64) -> f64 {
    let pitch = TAU / zp as f64;
    let tooth = phi0 + ((-phi0) / pitch).round() * pitch;
    tooth * zp as f64 / zr as f64
}

pub fn assembly(s: &PlanetarySpec) -> Result<AssemblyData, String> {
    s.check()?;
    let zr = s.ring();
    let sun_g = Spur::new(s.module, s.sun, s.pressure_angle, 0.0)?;
    let ring_g = Internal::new(s.module, zr, s.pressure_angle)?;
    let mut sun = generate(&GeneratorSpec::SpurGear { module: s.module, teeth: s.sun, pressure_angle: s.pressure_angle, shift: 0.0, width: s.width, bore: s.sun_bore, backlash: s.backlash })?;
    sun.name = format!("SONNE_Z{}", s.sun);
    let mut planet = generate(&GeneratorSpec::SpurGear { module: s.module, teeth: s.planet, pressure_angle: s.pressure_angle, shift: 0.0, width: s.width, bore: s.planet_bore, backlash: s.backlash })?;
    planet.name = format!("PLANET_Z{}", s.planet);
    let outer = 2.0 * ring_g.rf() + 6.0 * s.module;
    let mut ring = generate(&GeneratorSpec::InternalGear { module: s.module, teeth: zr, pressure_angle: s.pressure_angle, width: s.width, outer_diameter: outer, backlash: s.backlash })?;
    ring.name = format!("HOHLRAD_Z{zr}");
    let mut asm = AssemblyData::new(&format!("PLANETENGETRIEBE_{}_{}_{}", s.sun, s.planet, zr));
    let (ns, np, nr) = (asm.add_part(sun, None), asm.add_part(planet, None), asm.add_part(ring, None));
    let a = sun_g.r() + s.module * s.planet as f64 / 2.0;
    let mut id = asm.next_id;
    let mut add = |asm: &mut AssemblyData, part: &str, pl: Placement, first: bool| {
        let mut c = Component::new(id, part, pl);
        c.constraints.push(AsmConstraint::new(if first { AsmCType::Default } else { AsmCType::Fix }));
        asm.components.push(c);
        id += 1;
    };
    add(&mut asm, &ns, Placement::default(), true);
    let mut phi0 = 0.0;
    for k in 0..s.planets {
        let th = TAU * k as f64 / s.planets as f64;
        let phi = planet_turn(s.sun, s.planet, th);
        if k == 0 {
            phi0 = phi;
        }
        // sketch angle θ on OBEN maps to world (cos θ, 0, −sin θ); a turn about +Y adds to it
        let pos = crate::kernel::math::V3::new(a * th.cos(), 0.0, -a * th.sin());
        add(&mut asm, &np, Placement { rot: DQuat::from_rotation_y(phi), pos }, false);
    }
    add(&mut asm, &nr, Placement { rot: DQuat::from_rotation_y(ring_turn(s.planet, zr, phi0)), pos: crate::kernel::math::V3::ZERO }, false);
    asm.next_id = id;
    Ok(asm)
}
