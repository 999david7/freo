//! 2D-Konstruktion ribbon catalog: every command of the drafting engine placed on an
//! AutoCAD-style ribbon page and group, with its German label. The ribbon, the command browser
//! and tooltips read their texts from here; a test checks that no engine command with a menu
//! place is left out.

use super::D2Page;

/// One ribbon command: (engine id, German label).
pub type Item = (&'static str, &'static str);

/// A ribbon group: large buttons, small buttons (stacked by three) and the ▾ overflow menu. A
/// group with neither large nor small buttons is drawn collapsed: one button that opens its menu.
pub struct Grp {
    pub title: &'static str,
    pub big: &'static [Item],
    pub small: &'static [Item],
    pub more: &'static [Item],
}

/// The pages shown as contextual tabs while the 2D-Konstruktion is open, in order.
pub const PAGES: &[(D2Page, &str)] = &[
    (D2Page::Start, "Start"),
    (D2Page::Insert, "Einfügen"),
    (D2Page::Annotate, "Beschriften"),
    (D2Page::Param, "Parametrisch"),
    (D2Page::View, "Anzeige"),
    (D2Page::Manage, "Verwalten"),
    (D2Page::Output, "Ausgabe"),
    (D2Page::Blatt, "Blatt"),
    (D2Page::Model3d, "3D-Modell"),
];

// ------------------------------------------------------------------ Start

pub const START: &[Grp] = &[
    Grp {
        title: "Zeichnen",
        big: &[("line", "Linie"), ("pline", "Polylinie"), ("circle", "Kreis"), ("arc", "Bogen")],
        small: &[
            ("rectang", "Rechteck"),
            ("polygon", "Polygon"),
            ("ellipse", "Ellipse"),
            ("spline", "Spline"),
            ("hatch", "Schraffur"),
            ("text", "Text"),
        ],
        more: &[
            ("circle.cd", "Kreis: Mittelpunkt, Durchmesser"),
            ("circle.2p", "Kreis: 2 Punkte"),
            ("circle.3p", "Kreis: 3 Punkte"),
            ("circle.ttr", "Kreis: Tangente, Tangente, Radius"),
            ("circle.ttt", "Kreis: Tangente, Tangente, Tangente"),
            ("arc.sce", "Bogen: Start, Mittelpunkt, Ende"),
            ("arc.sca", "Bogen: Start, Mittelpunkt, Winkel"),
            ("arc.scl", "Bogen: Start, Mittelpunkt, Sehnenlänge"),
            ("arc.sea", "Bogen: Start, Ende, Winkel"),
            ("arc.sed", "Bogen: Start, Ende, Richtung"),
            ("arc.ser", "Bogen: Start, Ende, Radius"),
            ("arc.cse", "Bogen: Mittelpunkt, Start, Ende"),
            ("arc.csa", "Bogen: Mittelpunkt, Start, Winkel"),
            ("arc.csl", "Bogen: Mittelpunkt, Start, Sehnenlänge"),
            ("arc.continue", "Bogen: Weiter"),
            ("ellipse.axis", "Ellipse: Achse, Ende"),
            ("ellipse.arc", "Elliptischer Bogen"),
            ("spline.cv", "Spline: Steuerpunkte"),
            ("xline", "Konstruktionslinie"),
            ("ray", "Strahl"),
            ("point", "Punkt"),
            ("point.multiple", "Mehrere Punkte"),
            ("divide", "Teilen"),
            ("measure", "Messen"),
            ("donut", "Ring"),
            ("solid", "2D-Füllfläche"),
            ("mline", "Multilinie"),
            ("3dpoly", "3D-Polylinie"),
            ("helix", "Helix"),
            ("revcloud", "Revisionswolke: rechteckig"),
            ("revcloud.polygonal", "Revisionswolke: polygonal"),
            ("revcloud.freehand", "Revisionswolke: Freihand"),
            ("wipeout", "Abdecken"),
            ("region", "Region"),
            ("boundary", "Umgrenzung"),
            ("gradient", "Verlauf"),
            ("mtext", "Absatztext"),
        ],
    },
    Grp {
        title: "Ändern",
        big: &[],
        small: &[
            ("move", "Schieben"),
            ("copy", "Kopieren"),
            ("rotate", "Drehen"),
            ("mirror", "Spiegeln"),
            ("scale", "Skalieren"),
            ("stretch", "Strecken"),
            ("trim", "Stutzen"),
            ("extend", "Dehnen"),
            ("offset", "Versetzen"),
            ("fillet", "Abrunden"),
            ("chamfer", "Fase"),
            ("erase", "Löschen"),
        ],
        more: &[
            ("arrayrect", "Rechteckige Anordnung"),
            ("arraypolar", "Polare Anordnung"),
            ("arraypath", "Pfadanordnung"),
            ("arrayedit", "Anordnung bearbeiten"),
            ("explode", "Zerlegen"),
            ("join", "Verbinden"),
            ("break", "Bruch"),
            ("breakatpoint", "Bruch an Punkt"),
            ("lengthen", "Länge ändern"),
            ("blend", "Übergangskurve"),
            ("align", "Ausrichten"),
            ("pedit", "Polylinie bearbeiten"),
            ("splinedit", "Spline bearbeiten"),
            ("mledit", "Multilinie bearbeiten"),
            ("hatchedit", "Schraffur bearbeiten"),
            ("textedit", "Text bearbeiten"),
            ("overkill", "Doppelte Objekte löschen"),
            ("ncopy", "Verschachtelte Objekte kopieren"),
            ("chspace", "Bereich wechseln"),
            ("flatten", "Abflachen"),
            ("union", "Vereinigung (Regionen)"),
            ("subtract", "Differenz (Regionen)"),
            ("intersect", "Schnittmenge (Regionen)"),
            ("setbylayer", "Auf VonLayer setzen"),
            ("erase.selection", "Auswahl löschen"),
            ("group", "Gruppieren"),
            ("ungroup", "Gruppe auflösen"),
        ],
    },
    Grp {
        title: "Beschriftung",
        big: &[("dimlinear", "Bemaßung")],
        small: &[("mtext", "Absatztext"), ("mleader", "Führung"), ("table", "Tabelle")],
        more: &[("dimaligned", "Ausgerichtet"), ("dimradius", "Radius"), ("dimdiameter", "Durchmesser"), ("dimangular", "Winkel"), ("text", "Einzeiliger Text")],
    },
    Grp {
        title: "Dienstprogramme",
        big: &[],
        small: &[],
        more: &[
            ("dist", "Abstand"),
            ("area", "Fläche"),
            ("list", "Auflisten"),
            ("id", "Punkt-ID"),
            ("radius.measure", "Radius messen"),
            ("angle.measure", "Winkel messen"),
            ("volume.measure", "Volumen messen"),
            ("massprop", "Region/Masseneigenschaften"),
            ("count", "Zählen"),
            ("cal", "Rechner"),
            ("selectall", "Alles wählen"),
            ("qselect", "Schnellauswahl …"),
            ("find", "Suchen und Ersetzen …"),
            ("filter", "Filter …"),
            ("gcen", "Geometrischer Schwerpunkt"),
            ("bcount", "Blöcke zählen"),
            ("isolateobjects", "Objekte isolieren"),
            ("hideobjects", "Objekte ausblenden"),
            ("unisolateobjects", "Isolierung beenden"),
        ],
    },
];

/// Layer tools, as the ▾ menu of the Start page's Layer group.
pub const LAYER_TOOLS: &[Item] = &[
    ("layer.current", "Layer aktuell setzen …"),
    ("laymch", "Layer angleichen …"),
    ("laycur", "Auf aktuellen Layer ändern"),
    ("layiso", "Layer isolieren"),
    ("layuniso", "Layer-Isolierung aufheben"),
    ("layfrz", "Layer frieren"),
    ("layoff", "Layer ausschalten"),
    ("laylck", "Layer sperren"),
    ("layulk", "Layer entsperren"),
    ("layerp", "Vorheriger Layer"),
    ("laymrg", "Layer zusammenführen"),
    ("laydel", "Layer löschen"),
    ("copytolayer", "Auf anderen Layer kopieren"),
    ("laywalk", "Layerdurchgang"),
    ("laytrans", "Layer umsetzen …"),
    ("layerstate.save", "Layerstatus-Manager …"),
    ("matchprop", "Eigenschaften übertragen"),
];

// ------------------------------------------------------------------ Einfügen

pub const INSERT: &[Grp] = &[
    Grp {
        title: "Zwischenablage",
        big: &[("pasteclip", "Einfügen")],
        small: &[("copyclip", "Kopieren"), ("cutclip", "Ausschneiden"), ("pasteorig", "An Original")],
        more: &[("copybase", "Mit Basispunkt kopieren"), ("cutbase", "Mit Basispunkt ausschneiden"), ("pasteblock", "Als Block einfügen")],
    },
    Grp {
        title: "Block",
        big: &[("insert", "Einfügen")],
        small: &[("block", "Erstellen"), ("bedit", "Block-Editor"), ("base", "Basispunkt …")],
        more: &[
            ("blocks.description", "Blockbeschreibung"),
            ("blockreplace", "Block ersetzen"),
            ("burst", "Attribute zu Text zerlegen"),
            ("bscale", "Blockreferenzen skalieren"),
            ("bcount", "Blöcke zählen"),
            ("superhatch", "Superschraffur …"),
        ],
    },
    Grp {
        title: "Attribute",
        big: &[],
        small: &[],
        more: &[
            ("attdef", "Attribut definieren"),
            ("attedit", "Attribut bearbeiten"),
            ("battman", "Attributverwaltung"),
            ("-attedit", "Attribute global bearbeiten"),
            ("attsync", "Attribute synchronisieren"),
            ("gatte", "Attributwert global ändern"),
            ("attout", "Attribute exportieren …"),
            ("attin", "Attribute importieren …"),
            ("attdisp.normal", "Attributanzeige: normal"),
            ("attdisp.on", "Attributanzeige: ein"),
            ("attdisp.off", "Attributanzeige: aus"),
        ],
    },
    Grp {
        title: "Referenz",
        big: &[("xattach", "Zuordnen")],
        small: &[("xclip", "Zuschneiden"), ("refedit", "Referenz bearbeiten"), ("xref", "Referenz-Manager")],
        more: &[
            ("xbind", "Binden …"),
            ("xopen", "Referenz öffnen"),
            ("refset", "Zum Arbeitssatz hinzufügen"),
            ("refclose", "Referenzänderungen speichern"),
            ("imageattach", "Bild zuordnen …"),
        ],
    },
    Grp {
        title: "Import",
        big: &[("import", "Importieren"), ("pdfimport", "PDF-Import")],
        small: &[],
        more: &[],
    },
    Grp {
        title: "Verknüpfung",
        big: &[],
        small: &[],
        more: &[
            ("field", "Feld …"),
            ("updatefield", "Felder aktualisieren"),
            ("hyperlink", "Hyperlink …"),
            ("showurls", "Hyperlinks anzeigen"),
        ],
    },
    Grp {
        title: "Daten",
        big: &[],
        small: &[],
        more: &[
            ("dataextraction", "Daten-\nextraktion"),
            ("datalink", "Datenverknüpfung …"),
            ("datalinkupdate", "Verknüpfung aktualisieren"),
        ],
    },
    Grp {
        title: "Layout",
        big: &[],
        small: &[],
        more: &[
            ("layout.new", "Neues Layout"),
            ("layout.newarea", "Layout aus Bereich"),
        ],
    },
];

// ------------------------------------------------------------------ Beschriften

pub const ANNOTATE: &[Grp] = &[
    Grp {
        title: "Text",
        big: &[("mtext", "Absatztext")],
        small: &[("text", "Einzeiliger Text"), ("textedit", "Text bearbeiten"), ("txt2mtxt", "Text zu Absatztext")],
        more: &[("style", "Textstil …"), ("find", "Suchen und Ersetzen …"), ("field", "Feld …"), ("updatefield", "Felder aktualisieren")],
    },
    Grp {
        title: "Textwerkzeuge",
        big: &[],
        small: &[],
        more: &[
            ("tcase", "Groß-/Kleinschreibung"),
            ("scaletext", "Text skalieren"),
            ("justifytext", "Textausrichtung ändern"),
            ("textalign", "Texte bündig ausrichten"),
            ("torient", "Text lesbar drehen"),
            ("tcount", "Automatisch nummerieren"),
            ("textmask", "Text maskieren"),
            ("textunmask", "Maskierung entfernen"),
            ("tcircle", "Text einrahmen"),
            ("arctext", "Text am Bogen …"),
            ("txtexp", "Text in Geometrie zerlegen"),
        ],
    },
    Grp {
        title: "Bemaßungen",
        big: &[("dim", "Bemaßung"), ("dimlinear", "Linear")],
        small: &[
            ("dimaligned", "Ausgerichtet"),
            ("dimangular", "Winkel"),
            ("dimarc", "Bogenlänge"),
            ("dimradius", "Radius"),
            ("dimdiameter", "Durchmesser"),
            ("dimordinate", "Koordinaten"),
            ("dimcontinue", "Weiter"),
            ("dimbaseline", "Basislinie"),
            ("qdim", "Schnellbemaßung"),
        ],
        more: &[
            ("dimjogged", "Verkürzt (Radius)"),
            ("dimjogline", "Verkürzte Maßlinie"),
            ("dimspace", "Bemaßungsabstand"),
            ("dimbreak", "Bemaßung unterbrechen"),
            ("diminspect", "Prüfbemaßung"),
            ("dimedit.oblique", "Schräg"),
            ("dimtedit.home", "Text: Ausgangsposition"),
            ("dimtedit.angle", "Text: Winkel"),
            ("dimtedit.left", "Text: links"),
            ("dimtedit.center", "Text: zentriert"),
            ("dimtedit.right", "Text: rechts"),
            ("dimstyle.update", "Bemaßung aktualisieren"),
            ("dimoverride", "Bemaßung überschreiben"),
            ("dimreassociate", "Bemaßungen neu zuordnen"),
            ("dimupdate", "Auf aktuellen Bemaßungsstil setzen"),
            ("dimstyle.dimension", "Bemaßungsstil …"),
            ("tolerance", "Form- und Lagetoleranz"),
        ],
    },
    Grp {
        title: "Mittellinien",
        big: &[],
        small: &[],
        more: &[
            ("centermark", "Mittelpunktmarke"),
            ("dimcenter", "Mittelpunktmarke (DIMCEN)"),
            ("centerline", "Mittellinie"),
            ("breakline", "Bruchliniensymbol"),
        ],
    },
    Grp {
        title: "Führungslinien",
        big: &[("mleader", "Multi-\nführung")],
        small: &[("mleaderedit.add", "Führung hinzufügen"), ("mleaderedit.remove", "Führung entfernen"), ("mleaderalign", "Ausrichten")],
        more: &[("mleadercollect", "Sammeln"), ("mleaderstyle", "Multiführungsstil …")],
    },
    Grp {
        title: "Tabellen",
        big: &[("table", "Tabelle")],
        small: &[("tablestyle", "Tabellenstil …"), ("count", "Zählen")],
        more: &[],
    },
    Grp {
        title: "Markierung",
        big: &[],
        small: &[],
        more: &[
            ("revcloud", "Revisions-\nwolke"),
            ("wipeout", "Abdecken"),
            ("revcloud.polygonal", "Polygonal"),
            ("revcloud.freehand", "Freihand"),
        ],
    },
    Grp {
        title: "Beschriftungsskalierung",
        big: &[],
        small: &[],
        more: &[
            ("objectscale", "Maßstäbe hinzufügen/löschen"),
            ("aiobjectscaleadd", "Aktuellen Maßstab hinzufügen"),
            ("aiobjectscaleremove", "Aktuellen Maßstab löschen"),
            ("annoreset", "Positionen synchronisieren"),
            ("annovisible.current", "Nur aktueller Maßstab sichtbar"),
            ("annovisible.all", "Alle Maßstäbe sichtbar"),
            ("scalelistedit", "Maßstabsliste …"),
        ],
    },
    Grp {
        title: "Zeichnungsreihenfolge",
        big: &[],
        small: &[],
        more: &[
            ("draworder.front", "Nach vorne"),
            ("draworder.back", "Nach hinten"),
            ("hatchtoback", "Schraffuren nach hinten"),
            ("draworder.above", "Vor Objekte"),
            ("draworder.under", "Hinter Objekte"),
            ("texttofront.text", "Texte nach vorne"),
            ("texttofront.dimensions", "Bemaßungen nach vorne"),
            ("texttofront.leaders", "Führungen nach vorne"),
            ("texttofront.all", "Alle Beschriftungen nach vorne"),
        ],
    },
];

// ------------------------------------------------------------------ Parametrisch (additions)

/// Commands the Parametrisch page offers beyond its own groups.
pub const PARAM: &[Grp] = &[Grp {
    title: "Anzeige",
    big: &[],
    small: &[
        ("constraintbar", "Bedingungsleisten"),
        ("constraintbar.showall", "Alle zeigen"),
        ("constraintbar.hideall", "Alle ausblenden"),
        ("dcdisplay", "Dynamische Bemaßungen"),
        ("dcdisplay.showall", "Dyn. Bemaßungen zeigen"),
        ("dcdisplay.hideall", "Dyn. Bemaßungen ausblenden"),
    ],
    more: &[("constraintsettings", "Bedingungseinstellungen …"), ("parameters", "Parameter-Manager")],
}];

// ------------------------------------------------------------------ Ansicht

pub const VIEW: &[Grp] = &[
    Grp {
        title: "Zoom",
        big: &[("zoom.extents", "Grenzen"), ("zoom.window", "Fenster")],
        small: &[("zoom.in", "Vergrößern"), ("zoom.out", "Verkleinern"), ("zoom.previous", "Vorher")],
        more: &[("zoom.all", "Alles"), ("zoom.object", "Objekt"), ("zoom.realtime", "Echtzeit"), ("zoom.dynamic", "Dynamisch")],
    },
    Grp {
        title: "Navigieren",
        big: &[("pan", "Pan")],
        small: &[("pan.left", "Links"), ("pan.right", "Rechts"), ("pan.up", "Oben")],
        more: &[("pan.down", "Unten"), ("view", "Benannte Ansichten …"), ("regen", "Regenerieren"), ("regenall", "Alles regenerieren"), ("redraw", "Neu zeichnen")],
    },
    Grp {
        title: "Ansichtsfenster",
        big: &[("vports", "Ansichts-\nfenster")],
        small: &[("vports.1", "1 Ansichtsfenster"), ("vports.2", "2 Ansichtsfenster"), ("vports.4", "4 Ansichtsfenster")],
        more: &[("vports.3", "3 Ansichtsfenster"), ("vports.named", "Benannte Ansichtsfenster …"), ("mview.polygonal", "Polygonales Ansichtsfenster"), ("vpclip", "Ansichtsfenster zuschneiden")],
    },
    Grp {
        title: "Koordinaten",
        big: &[],
        small: &[],
        more: &[
            ("ucs.world", "BKS: Welt"),
            ("ucs.origin", "BKS: Ursprung"),
            ("ucs.3point", "BKS: 3 Punkte"),
            ("ucs.view", "BKS: Ansicht"),
            ("ucs.z", "BKS: Z-Drehung"),
            ("plan", "Draufsicht"),
        ],
    },
    Grp {
        title: "Anzeige",
        big: &[],
        small: &[("attdisp.normal", "Attribute normal"), ("annovisible.all", "Alle Beschriftungen"), ("document.next", "Nächste Zeichnung")],
        more: &[("document.prev", "Vorherige Zeichnung"), ("attdisp.on", "Attribute ein"), ("attdisp.off", "Attribute aus"), ("annovisible.current", "Nur aktueller Beschriftungsmaßstab")],
    },
];

// ------------------------------------------------------------------ Verwalten

pub const MANAGE: &[Grp] = &[
    Grp {
        title: "Stile",
        big: &[],
        small: &[
            ("style", "Textstil …"),
            ("dimstyle", "Bemaßungsstil …"),
            ("tablestyle", "Tabellenstil …"),
            ("mleaderstyle", "Multiführungsstil …"),
            ("mlstyle", "Multilinienstil …"),
            ("ddptype", "Punktstil …"),
        ],
        more: &[("rename", "Umbenennen"), ("scalelistedit", "Maßstabsliste …")],
    },
    Grp {
        title: "Eigenschaften",
        big: &[("properties", "Eigen-\nschaften")],
        small: &[("color", "Farbe …"), ("linetype", "Linientyp …"), ("lweight", "Linienstärke …")],
        more: &[("matchprop", "Eigenschaften übertragen"), ("thickness", "Objekthöhe"), ("plotstyle", "Plotstil …")],
    },
    Grp {
        title: "Zeichnung",
        big: &[],
        small: &[("units", "Einheiten …"), ("limits", "Limiten …"), ("dsettings", "Zeichenhilfen …")],
        more: &[("options", "Optionen …"), ("setvar", "Systemvariable"), ("time", "Zeit"), ("status", "Status")],
    },
    Grp {
        title: "Bereinigen",
        big: &[],
        small: &[],
        more: &[
            ("audit", "Prüfen"),
            ("overkill", "Doppelte löschen"),
            ("recover", "Wiederherstellen …"),
            ("drawingrecovery", "Wiederherstellungs-Manager"),
        ],
    },
    Grp {
        title: "Vergleichen",
        big: &[],
        small: &[],
        more: &[
            ("compare", "Zeichnungen\nvergleichen"),
        ],
    },
    Grp {
        title: "Anwendungen",
        big: &[],
        small: &[],
        more: &[
            ("appload", "Anwendung\nladen"),
            ("script", "Skript ausführen"),
            ("aliasedit", "Befehlsaliase …"),
            ("mocoro", "Schieben/Kopieren/Drehen"),
            ("extrim", "Erweitertes Stutzen"),
            ("burst", "Attribute zu Text zerlegen"),
            ("blockreplace", "Block ersetzen"),
        ],
    },
];

// ------------------------------------------------------------------ Ausgabe

pub const OUTPUT: &[Grp] = &[
    Grp {
        title: "Plotten",
        big: &[("plot", "Plotten"), ("preview", "Voransicht")],
        small: &[("pagesetup", "Seiteneinrichtung …"), ("plottermanager", "Plotter-Manager"), ("stylesmanager", "Plotstil-Manager")],
        more: &[],
    },
    Grp {
        title: "Exportieren",
        big: &[("exportpdf", "PDF")],
        small: &[("export", "Exportieren …"), ("publish", "Stapelplot …"), ("pdfbook", "Blattbuch als PDF")],
        more: &[("etransmit", "eTransmit (Zeichnung mit Referenzen weitergeben) …")],
    },
];

// ------------------------------------------------------------------ Blatt (additions)

pub const SHEET: &[Grp] = &[Grp {
    title: "Layouts",
    big: &[],
    small: &[("layout.new", "Neues Layout"), ("layout.newarea", "Layout aus Bereich"), ("pagesetup", "Seiteneinrichtung …")],
    more: &[("mview.polygonal", "Polygonales Ansichtsfenster"), ("vpclip", "Ansichtsfenster zuschneiden"), ("chspace", "Bereich wechseln")],
}];

// ------------------------------------------------------------------ 3D-Modellierung

/// AutoCAD's 3D Modeling workspace. The page also has an Ansicht group of its own (views and
/// visual styles), drawn in front of these.
pub const MODEL3D: &[Grp] = &[
    Grp {
        title: "Grundkörper",
        big: &[("box", "Quader"), ("cylinder", "Zylinder"), ("sphere", "Kugel")],
        small: &[("cone", "Kegel"), ("wedge", "Keil"), ("torus", "Torus")],
        more: &[("pyramid", "Pyramide")],
    },
    Grp {
        title: "Körper erstellen",
        big: &[("extrude", "Extrusion"), ("presspull", "Drücken/\nZiehen"), ("revolve", "Rotation")],
        small: &[("sweep", "Sweep"), ("loft", "Anheben")],
        more: &[],
    },
    Grp {
        title: "Boolesch",
        big: &[],
        small: &[("union", "Vereinigung"), ("subtract", "Differenz"), ("intersect", "Schnittmenge")],
        more: &[("interfere", "Überlagerung prüfen …")],
    },
    Grp {
        title: "Körper bearbeiten",
        big: &[],
        small: &[("filletedge", "Kanten abrunden"), ("chamferedge", "Kanten fasen"), ("slice", "Kappen")],
        more: &[("section", "Querschnitt (Schnittkontur)"), ("convtosolid", "Netz in Volumenkörper konvertieren")],
    },
    Grp {
        title: "3D ändern",
        big: &[],
        small: &[("3dmove", "3D-Schieben"), ("3drotate", "3D-Drehen"), ("3dscale", "3D-Skalieren")],
        more: &[("rotate3d", "Um Achse drehen"), ("mirror3d", "3D-Spiegeln"), ("3darray", "3D-Reihe"), ("align", "Ausrichten")],
    },
    Grp {
        title: "Ableiten",
        big: &[],
        small: &[("flatshot", "Flachschnappschuss"), ("xedges", "Kanten extrahieren"), ("massprop", "Masseneigenschaften")],
        more: &[("stlout", "STL-Export …")],
    },
];

/// The groups of a page that are drawn from the catalog.
pub fn groups(page: D2Page) -> &'static [Grp] {
    match page {
        D2Page::Start => START,
        D2Page::Insert => INSERT,
        D2Page::Annotate => ANNOTATE,
        D2Page::Param => PARAM,
        D2Page::View => VIEW,
        D2Page::Manage => MANAGE,
        D2Page::Output => OUTPUT,
        D2Page::Blatt => SHEET,
        D2Page::Model3d => MODEL3D,
    }
}

/// Every catalog item, page by page.
pub fn all_items() -> impl Iterator<Item = (D2Page, &'static str, Item)> {
    PAGES.iter().flat_map(|(p, _)| groups(*p).iter().flat_map(move |g| g.big.iter().chain(g.small).chain(g.more).map(move |i| (*p, g.title, *i)))).chain(LAYER_TOOLS.iter().map(|i| (D2Page::Start, "Layer", *i)))
}

/// The German label of a command: the catalog's, else the one SolidWork's German command list
/// gives, else none.
pub fn label(id: &str) -> Option<&'static str> {
    all_items().find(|(_, _, (i, _))| *i == id).map(|(_, _, (_, l))| l.trim_end_matches(" …")).or_else(|| crate::draft::de::command_label(id))
}

/// German names of the top levels of the engine's (AutoCAD) menu paths.
pub fn menu_de(top: &str) -> &'static str {
    match top {
        "File" => "Datei",
        "Edit" => "Bearbeiten",
        "View" => "Ansicht",
        "Insert" => "Einfügen",
        "Format" => "Format",
        "Tools" => "Extras",
        "Draw" => "Zeichnen",
        "Dimension" => "Bemaßung",
        "Modify" => "Ändern",
        "Window" => "Fenster",
        _ => "Weitere",
    }
}

/// Commands with a menu place that are deliberately not on the ribbon: Datei commands the
/// module's own Datei group handles, and the layer manager it has its own window for.
pub const NOT_ON_RIBBON: &[&str] = &["new", "open", "close", "closeall", "qsave", "saveas", "u", "redo", "layer", "autoconstrain", "delconstraint"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_menu_command_is_on_the_ribbon() {
        // the Parametrisch page draws its constraint buttons from its own lists
        let own = super::super::extra::GEOM.iter().map(|g| g.0).chain(super::super::extra::DIMC.iter().map(|d| d.0));
        let ids: std::collections::HashSet<&str> = all_items().map(|(_, _, (i, _))| i).chain(own).collect();
        let missing: Vec<&str> =
            crate::draft::engine::cmd::command_specs().iter().filter(|c| !c.menu.is_empty() && !ids.contains(c.id) && !NOT_ON_RIBBON.contains(&c.id)).map(|c| c.id).collect();
        assert!(missing.is_empty(), "engine commands missing from the 2D ribbon: {missing:?}");
    }

    #[test]
    fn every_ribbon_command_exists() {
        let bad: Vec<&str> = all_items().map(|(_, _, (i, _))| i).filter(|i| crate::draft::engine::cmd::find_command(i).is_none()).collect();
        assert!(bad.is_empty(), "ribbon commands the engine does not know: {bad:?}");
    }
}
