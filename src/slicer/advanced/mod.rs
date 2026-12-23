//! Advanced and experimental slicing: the features of the advanced slicing specification
//! (feature IDs A01..I06), built on the planar pipeline in `plan` / `gcode`.
//!
//! - [`ir`]: per-point toolpath extras (non-planar Z, width, height, flow, tool, orientation)
//!   and volume accounting; [`settings`]: the versioned `Advanced` block of the process;
//!   [`machine`]: machine capabilities and feature gates;
//! - [`pipeline`]: orchestration around the planar planner; [`validate`]: plan validation,
//!   collision simulation and the G-code parser for round trips;
//! - geometry: [`field`] (height fields, deposit grid), [`adaptive`], [`nonplanar`],
//!   [`warp`] (curved, conical, belt);
//! - [`expr`]: sandboxed expressions; [`order`]: path order and thermal order;
//!   [`engineering`] and [`materials`]: estimates and material data.
//!
//! Status, tests, limitations and supported machines of every feature are tracked in
//! `docs/SLICER_ADVANCED_LEDGER.md`.

pub mod adaptive;
pub mod engineering;
pub mod expr;
pub mod field;
pub mod fixtures;
pub mod ir;
pub mod machine;
pub mod materials;
pub mod motion;
pub mod nonplanar;
pub mod order;
pub mod patterns;
pub mod pipeline;
pub mod sequential;
pub mod settings;
pub mod tools;
pub mod validate;
pub mod walls;
pub mod warp;

/// What the advanced pipeline did for one slice (shown in the statistics and diagnostics).
#[derive(Clone, Debug, Default)]
pub struct Report {
    /// features that ran, experimental ones, and those switched off by a machine gate
    pub used: Vec<String>,
    pub experimental: Vec<String>,
    pub blocked: Vec<String>,
    pub nonplanar: Option<nonplanar::Report>,
    pub warp: Option<warp::Report>,
    pub validation: Option<validate::Report>,
    pub estimates: Option<engineering::Estimates>,
    pub target_mass: Option<engineering::MassSolve>,
    /// travel saved by path order optimisation (mm)
    pub travel_saved: f64,
    pub tools: Option<tools::Report>,
}
