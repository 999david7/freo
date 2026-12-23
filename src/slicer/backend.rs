//! Manufacturing technologies (§19) and which output each may receive. FDM is the production
//! backend; masked stereolithography (MSLA) is experimental (its output follows published
//! file structures but has not been run on hardware); every other technology is unavailable
//! until a backend exists and has been validated. Output for one technology is never written
//! for another.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Technology {
    Fdm,
    Msla,
    LaserSla,
    Dlp,
    Sls,
    Mjf,
    BinderJet,
    MaterialJet,
    Ded,
    Lpbf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Production,
    Experimental(&'static str),
    Unavailable(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    GCode,
    /// Prusa SL1 archive (PNG layers + config.ini)
    Sl1,
    /// PNG layer stack with a JSON description
    PngStack,
}

impl Technology {
    pub const ALL: [Technology; 10] = [Technology::Fdm, Technology::Msla, Technology::LaserSla, Technology::Dlp, Technology::Sls, Technology::Mjf, Technology::BinderJet, Technology::MaterialJet, Technology::Ded, Technology::Lpbf];
    pub fn name(self) -> &'static str {
        match self {
            Technology::Fdm => "FDM/FFF",
            Technology::Msla => "MSLA (LCD-Harz)",
            Technology::LaserSla => "Laser-SLA",
            Technology::Dlp => "DLP",
            Technology::Sls => "SLS",
            Technology::Mjf => "MJF",
            Technology::BinderJet => "Binder Jetting",
            Technology::MaterialJet => "Material Jetting",
            Technology::Ded => "DED",
            Technology::Lpbf => "L-PBF (Metall)",
        }
    }
    pub fn status(self) -> Status {
        match self {
            Technology::Fdm => Status::Production,
            Technology::Msla => Status::Experimental("Belichtungsmasken und SL1/PNG-Ausgabe umgesetzt und getestet, nicht an einem Drucker validiert."),
            Technology::Dlp => Status::Unavailable("DLP braucht Projektor-Kalibrierung (Verzeichnung, Helligkeitsverteilung) – nicht umgesetzt."),
            Technology::LaserSla => Status::Unavailable("Laser-SLA braucht Scanpfade für Galvanometer – nicht umgesetzt."),
            _ => Status::Unavailable("Kein Backend vorhanden; wird erst nach Validierung freigegeben."),
        }
    }
    pub fn outputs(self) -> &'static [Output] {
        match self {
            Technology::Fdm => &[Output::GCode],
            Technology::Msla => &[Output::Sl1, Output::PngStack],
            _ => &[],
        }
    }
}

/// Refuses an output the technology cannot take or a technology without a backend.
pub fn check(t: Technology, o: Output) -> Result<(), String> {
    if let Status::Unavailable(why) = t.status() {
        return Err(format!("{}: {}", t.name(), why));
    }
    if !t.outputs().contains(&o) {
        return Err(format!("{:?} ist keine Ausgabe für {} – Daten für eine andere Technik werden nicht erzeugt.", o, t.name()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outputs_are_bound_to_their_technology() {
        assert!(check(Technology::Fdm, Output::GCode).is_ok());
        assert!(check(Technology::Fdm, Output::Sl1).is_err());
        assert!(check(Technology::Msla, Output::GCode).is_err());
        assert!(check(Technology::Msla, Output::Sl1).is_ok());
        for t in Technology::ALL {
            if matches!(t.status(), Status::Unavailable(_)) {
                assert!(t.outputs().is_empty());
                assert!(check(t, Output::GCode).is_err());
            }
        }
    }
}
