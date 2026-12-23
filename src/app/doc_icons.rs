//! The document icons of assets/Icons/File-Extensions (one per file extension), drawn in the
//! file lists of the Startseite, the Öffnen/Speichern-Dialoge and the search. The 64 px PNGs that
//! scripts/file-icons.sh makes are built into the program.

use egui::{Color32, Painter, Rect, TextureHandle, TextureOptions};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

macro_rules! icons {
    ($($ext:literal),* $(,)?) => {
        const ICONS: &[(&str, &[u8])] = &[$(($ext, include_bytes!(concat!("../../assets/Icons/File-Extensions/png/64x64/", $ext, ".png")))),*];
    };
}
icons!(
    "swprt", "pfprt", "swasm", "pfasm", "swdrw", "pfdrw", "prti", "swslice", "swcam", "swsim", "swsch", "swanim", "swmat", "swlib", "swrnd", "swwire", "swbom", "swproj",
    "swtpl", "swmacro", "swfrm", "swnote", "stp", "step", "p21", "stl", "obj", "prt", "asm", "dwg", "3mf", "gltf", "ply", "wrl", "drw", "dxf", "dwt", "dws", "dwf", "dwfx", "dxe", "dst",
    "bak", "sv$", "dwl", "dwl2", "ctb", "stb", "pc3", "pmp", "lin", "pat", "shp", "shx", "lsp", "fas", "vlx", "arx", "scr", "cuix", "arg", "atc", "iges", "igs", "sat",
    "3ds",
);

/// The extension of `name` that has a document icon, lower case. A Creo version number
/// (`teil.prt.3`) is skipped.
pub fn icon_ext(name: &str) -> Option<&'static str> {
    let n = name.to_lowercase();
    let mut base = n.as_str();
    if let Some((b, v)) = base.rsplit_once('.') {
        if !v.is_empty() && v.chars().all(|c| c.is_ascii_digit()) && b.contains('.') {
            base = b;
        }
    }
    let ext = base.rsplit_once('.')?.1;
    ICONS.iter().find(|(e, _)| *e == ext).map(|(e, _)| *e)
}

fn texture(ctx: &egui::Context, ext: &'static str) -> Option<TextureHandle> {
    static CACHE: OnceLock<Mutex<HashMap<&'static str, Option<TextureHandle>>>> = OnceLock::new();
    let mut cache = CACHE.get_or_init(Default::default).lock().ok()?;
    cache
        .entry(ext)
        .or_insert_with(|| {
            let bytes = ICONS.iter().find(|(e, _)| *e == ext)?.1;
            let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).ok()?.to_rgba8();
            let pixels = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
            Some(ctx.load_texture(format!("doc_icon_{ext}"), pixels, TextureOptions::LINEAR))
        })
        .clone()
}

/// Draws the document icon of file `name` into `rect`; false when it has none (the caller then
/// draws its own symbol).
pub fn paint(painter: &Painter, rect: Rect, name: &str) -> bool {
    let Some(tex) = icon_ext(name).and_then(|e| texture(painter.ctx(), e)) else { return false };
    painter.image(tex.id(), rect, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_icon_decodes_and_names_map_to_it() {
        for (ext, bytes) in ICONS {
            let img = image::load_from_memory(bytes).unwrap_or_else(|e| panic!("{ext}: {e}"));
            assert_eq!((img.width(), img.height()), (64, 64), "{ext}");
        }
        assert_eq!(icon_ext("Teil.SWPRT"), Some("swprt"));
        assert_eq!(icon_ext("raspberry pi tv.pfprt"), Some("pfprt"));
        assert_eq!(icon_ext("welle.prt.3"), Some("prt"));
        assert_eq!(icon_ext("idee0001-2.prti"), Some("prti"));
        assert_eq!(icon_ext("notizen.pdf"), None);
        assert_eq!(icon_ext("ordner"), None);
        assert_eq!(icon_ext("plan.sv$"), Some("sv$"));
        // every row of types.tsv has its built-in icon
        let table = include_str!("../../assets/Icons/File-Extensions/types.tsv");
        let rows: Vec<&str> = table.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')).filter_map(|l| l.split('\t').next()).collect();
        assert_eq!(rows, ICONS.iter().map(|(e, _)| *e).collect::<Vec<_>>());
    }
}
