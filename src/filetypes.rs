//! SolidWork's own file types. Files are saved with the `.sw*` extensions; the `.pf*`
//! extensions of earlier versions still open as the same type.

/// Individual mechanical part
pub const PART: &str = "swprt";
/// Mechanical assembly
pub const ASSEMBLY: &str = "swasm";
/// 2D drawing of a part or assembly
pub const DRAWING: &str = "swdrw";
/// Electronic schematic and board (Leiterplatte project)
pub const SCHEMATIC: &str = "swsch";
/// CNC manufacturing setup
pub const CAM: &str = "swcam";
/// Engineering simulation (Live-Simulation study)
pub const SIM: &str = "swsim";
/// 3D printing slicer project
pub const SLICE: &str = "swslice";
/// Mechanical animation (Mechanismus analysis result)
pub const ANIM: &str = "swanim";
/// Material definition
pub const MATERIAL: &str = "swmat";
/// Component library (a collection of parts)
pub const LIBRARY: &str = "swlib";
/// Rendering project (Render Studio settings and view)
pub const RENDER: &str = "swrnd";
/// Electrical wiring of an assembly (Assembler wires and programs)
pub const WIRING: &str = "swwire";
/// Bill of materials
pub const BOM: &str = "swbom";
/// Complete engineering project (the files that belong together)
pub const PROJECT: &str = "swproj";
/// Document template (a part or assembly to start new documents from)
pub const TEMPLATE: &str = "swtpl";
/// Automation macro (a list of modelling commands)
pub const MACRO: &str = "swmacro";

/// Drawing format: border, title block and texts of a sheet, used by drawings
pub const FORMAT: &str = "swfrm";
/// Notebook: pages of notes and sketches with parameters for parts
pub const NOTEBOOK: &str = "swnote";

/// Every current extension.
pub const ALL: &[&str] = &[PART, ASSEMBLY, DRAWING, SCHEMATIC, CAM, SIM, SLICE, ANIM, MATERIAL, LIBRARY, RENDER, WIRING, BOM, PROJECT, TEMPLATE, MACRO, FORMAT, NOTEBOOK];

/// Extensions of earlier versions, by the type they open as.
pub const LEGACY: &[(&str, &str)] = &[("pfprt", PART), ("pfasm", ASSEMBLY), ("pfdrw", DRAWING)];

/// The current extension of a file name or path, with legacy extensions mapped to the current
/// one, lower case, without the dot.
pub fn ext_of(name: &str) -> Option<&'static str> {
    let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
    if ext.contains('/') || ext.contains('\\') {
        return None;
    }
    for e in ALL {
        if ext == *e {
            return Some(e);
        }
    }
    LEGACY.iter().find(|(old, _)| ext == *old).map(|(_, new)| *new)
}

pub fn path_ext(p: &std::path::Path) -> Option<&'static str> {
    ext_of(&p.to_string_lossy())
}

pub fn is_part(name: &str) -> bool {
    ext_of(name) == Some(PART)
}
pub fn is_assembly(name: &str) -> bool {
    ext_of(name) == Some(ASSEMBLY)
}
pub fn is_drawing(name: &str) -> bool {
    ext_of(name) == Some(DRAWING)
}
/// Part, assembly or drawing (current or legacy extension).
pub fn is_model(name: &str) -> bool {
    matches!(ext_of(name), Some(PART | ASSEMBLY | DRAWING))
}
/// One of the files that are not a part, assembly or drawing (tool projects, materials,
/// libraries, templates, macros, projects …): they open through `App::open_tool_file`.
pub fn is_tool_file(name: &str) -> bool {
    ext_of(name).is_some_and(|e| !matches!(e, PART | ASSEMBLY | DRAWING))
}

/// Where a document opened from `p` is saved with the current extension `ext` ("swprt" …):
/// `p` itself if it already has it, otherwise the same name next to it with `ext` (an older
/// `.pfprt`, an imported `.stp` or a Creo `teil.prt.3` becomes `teil.swprt`). The original stays.
pub fn current_path(p: &std::path::Path, ext: &str) -> std::path::PathBuf {
    if p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)) {
        return p.to_path_buf();
    }
    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    // Creo version number (teil.prt.3) and then the extension itself
    let base = match name.rsplit_once('.') {
        Some((b, v)) if !v.is_empty() && v.chars().all(|c| c.is_ascii_digit()) && b.contains('.') => b.to_string(),
        _ => name,
    };
    let stem = base.rsplit_once('.').map(|(s, _)| s.to_string()).unwrap_or(base);
    p.with_file_name(format!("{stem}.{ext}"))
}

/// Extensions a file dialog for opening parts accepts (current and legacy).
pub const PART_OPEN: &[&str] = &["swprt", "pfprt"];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_extensions_open_as_the_new_types() {
        assert!(is_part("a/b/Teil.PFPRT"));
        assert!(is_part("teil.swprt"));
        assert!(is_assembly("x.pfasm") && is_drawing("x.pfdrw"));
        assert_eq!(ext_of("x.swanim"), Some(ANIM));
        assert!(is_tool_file("x.swmacro") && is_tool_file("x.SWPROJ") && !is_tool_file("x.swprt"));
        assert_eq!(ext_of("ordner.swprt/datei"), None);
        assert!(!is_model("x.step"));
    }
    #[test]
    fn documents_are_always_saved_as_sw_files() {
        use std::path::{Path, PathBuf};
        assert_eq!(current_path(Path::new("/a/Teil.swprt"), PART), PathBuf::from("/a/Teil.swprt"));
        assert_eq!(current_path(Path::new("/a/Teil.PFPRT"), PART), PathBuf::from("/a/Teil.swprt"));
        assert_eq!(current_path(Path::new("/a/gehaeuse.v2.pfasm"), ASSEMBLY), PathBuf::from("/a/gehaeuse.v2.swasm"));
        assert_eq!(current_path(Path::new("/a/x.pfdrw"), DRAWING), PathBuf::from("/a/x.swdrw"));
        assert_eq!(current_path(Path::new("/a/welle.stp"), PART), PathBuf::from("/a/welle.swprt"));
        assert_eq!(current_path(Path::new("/a/welle.prt.3"), PART), PathBuf::from("/a/welle.swprt"));
    }
}
