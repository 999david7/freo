//! German texts for 2D-Konstruktion: the commands SolidWork offers under German names, and the
//! engine's prompts and options as shown on the command line. Written for SolidWork; the engine
//! itself keeps speaking English, so typed German options are mapped back before they reach it.

/// German command names (typed on the command line) → engine command ids.
pub const COMMANDS: &[(&str, &str, &str)] = &[
    // (German name, engine id, label shown in lists)
    ("LINIE", "line", "Linie"),
    ("PLINIE", "pline", "Polylinie"),
    ("KREIS", "circle", "Kreis"),
    ("BOGEN", "arc", "Bogen"),
    ("RECHTECK", "rectang", "Rechteck"),
    ("POLYGON", "polygon", "Polygon"),
    ("ELLIPSE", "ellipse", "Ellipse"),
    ("SPLINE", "spline", "Spline"),
    ("PUNKT", "point", "Punkt"),
    ("KLINIE", "xline", "Konstruktionslinie"),
    ("STRAHL", "ray", "Strahl"),
    ("RING", "donut", "Ring"),
    ("SCHRAFF", "hatch", "Schraffur"),
    ("TEXT", "text", "Text"),
    ("MTEXT", "mtext", "Absatztext"),
    ("LOESCHEN", "erase", "Löschen"),
    ("LÖSCHEN", "erase", "Löschen"),
    ("SCHIEBEN", "move", "Schieben"),
    ("KOPIEREN", "copy", "Kopieren"),
    ("DREHEN", "rotate", "Drehen"),
    ("VARIA", "scale", "Skalieren"),
    ("SKALIEREN", "scale", "Skalieren"),
    ("SPIEGELN", "mirror", "Spiegeln"),
    ("STRECKEN", "stretch", "Strecken"),
    ("VERSETZ", "offset", "Versetzen"),
    ("STUTZEN", "trim", "Stutzen"),
    ("DEHNEN", "extend", "Dehnen"),
    ("ABRUNDEN", "fillet", "Abrunden"),
    ("FASE", "chamfer", "Fase"),
    ("URSPRUNG", "explode", "Zerlegen"),
    ("ZERLEGEN", "explode", "Zerlegen"),
    ("BRUCH", "break", "Brechen"),
    ("VERBINDEN", "join", "Verbinden"),
    ("REIHE", "array", "Reihe"),
    ("LAENGE", "lengthen", "Länge ändern"),
    ("BEMLINEAR", "dimlinear", "Lineare Bemaßung"),
    ("BEMAUSG", "dimaligned", "Ausgerichtete Bemaßung"),
    ("BEMRADIUS", "dimradius", "Radiusbemaßung"),
    ("BEMDURCHM", "dimdiameter", "Durchmesserbemaßung"),
    ("BEMWINKEL", "dimangular", "Winkelbemaßung"),
    ("BEMWEITER", "dimcontinue", "Kettenbemaßung"),
    ("BEMBASIS", "dimbaseline", "Basislinienbemaßung"),
    ("FUEHRUNG", "mleader", "Hinweislinie"),
    ("MITTELLINIE", "centerline", "Mittellinie"),
    ("MITTELPUNKT", "centermark", "Mittelpunktmarke"),
    ("ABSTAND", "dist", "Abstand messen"),
    ("FLAECHE", "area", "Fläche messen"),
    ("LISTE", "list", "Auflisten"),
    ("BLOCK", "block", "Block erstellen"),
    ("EINFUEGE", "insert", "Block einfügen"),
    ("ALLES", "selectall", "Alles wählen"),
    ("ZURUECK", "undo", "Zurück"),
    ("Z", "undo", "Zurück"),
    ("WIEDERH", "redo", "Wiederherstellen"),
    ("ZOOM", "zoom", "Zoom"),
    ("PAN", "pan", "Pan"),
    ("REGEN", "regen", "Regenerieren"),
    ("EIGENSCHAFTEN", "properties", "Eigenschaften"),
    ("EIGANPASS", "matchprop", "Eigenschaften übertragen"),
    ("BEMBOGEN", "dimarc", "Bogenlängenbemaßung"),
    ("BEMKOORD", "dimordinate", "Koordinatenbemaßung"),
    ("SBEM", "qdim", "Schnellbemaßung"),
    ("BEMVERKUERZT", "dimjogged", "Verkürzte Radiusbemaßung"),
    ("BEMABSTAND", "dimspace", "Bemaßungsabstand"),
    ("BEMBRUCH", "dimbreak", "Bemaßung unterbrechen"),
    ("BEMPRÜF", "diminspect", "Prüfbemaßung"),
    ("BEMTEDIT", "dimtedit", "Bemaßungstext bearbeiten"),
    ("BEMSTIL", "dimstyle", "Bemaßungsstil"),
    ("MFÜHRUNG", "mleader", "Multiführung"),
    ("MFUEHRUNG", "mleader", "Multiführung"),
    ("MFÜHRUNGSTIL", "mleaderstyle", "Multiführungsstil"),
    ("SFÜHRUNG", "qleader", "Schnellführung"),
    ("TOLERANZ", "tolerance", "Form- und Lagetoleranz"),
    ("REVWOLKE", "revcloud", "Revisionswolke"),
    ("ABDECKEN", "wipeout", "Abdecken"),
    ("MLINIE", "mline", "Multilinie"),
    ("MLSTIL", "mlstyle", "Multilinienstil"),
    ("MLEDIT", "mledit", "Multilinie bearbeiten"),
    ("TEILEN", "divide", "Teilen"),
    ("MESSEN", "measure", "Messen"),
    ("UMGRENZUNG", "boundary", "Umgrenzung"),
    ("VERLAUF", "gradient", "Verlauf"),
    ("SOLID", "solid", "2D-Füllfläche"),
    ("3DPOLY", "3dpoly", "3D-Polylinie"),
    ("WENDEL", "helix", "Helix"),
    ("SCHRAFFEDIT", "hatchedit", "Schraffur bearbeiten"),
    ("TEXTEDIT", "textedit", "Text bearbeiten"),
    ("TXT2MTXT", "txt2mtxt", "Text in Absatztext"),
    ("STIL", "style", "Textstil"),
    ("TABELLE", "table", "Tabelle"),
    ("TABSTIL", "tablestyle", "Tabellenstil"),
    ("FELDBEARB", "tabledit", "Tabellenzelle bearbeiten"),
    ("ANORDNUNG", "array", "Anordnung"),
    ("ANORDNUNGRECHTECK", "arrayrect", "Rechteckige Anordnung"),
    ("ANORDNUNGPOLAR", "arraypolar", "Polare Anordnung"),
    ("ANORDNUNGPFAD", "arraypath", "Pfadanordnung"),
    ("ANORDNUNGBEARB", "arrayedit", "Anordnung bearbeiten"),
    ("PEDIT", "pedit", "Polylinie bearbeiten"),
    ("SPLINEDIT", "splinedit", "Spline bearbeiten"),
    ("AUSRICHTEN", "align", "Ausrichten"),
    ("ÜBERGANG", "blend", "Übergangskurve"),
    ("UMKEHREN", "reverse", "Umkehren"),
    ("BRUCHPUNKT", "breakatpoint", "Bruch an Punkt"),
    ("ÜBERKILL", "overkill", "Doppelte Objekte löschen"),
    ("ABFLACHEN", "flatten", "Abflachen"),
    ("VEREINIG", "union", "Vereinigung"),
    ("DIFFERENZ", "subtract", "Differenz"),
    ("SCHNITTMENGE", "intersect", "Schnittmenge"),
    ("REGION", "region", "Region"),
    ("GRUPPE", "group", "Gruppe"),
    ("GRUPPEAUFL", "ungroup", "Gruppe auflösen"),
    ("ZEICHREIHENF", "draworder", "Zeichnungsreihenfolge"),
    ("ATTDEF", "attdef", "Attribut definieren"),
    ("ATTEDIT", "attedit", "Attribut bearbeiten"),
    ("ATTSYNC", "attsync", "Attribute synchronisieren"),
    ("BATTMAN", "battman", "Blockattributverwaltung"),
    ("BLOCKEDIT", "bedit", "Block-Editor"),
    ("BBEARB", "bedit", "Block-Editor"),
    ("BASIS", "base", "Basispunkt"),
    ("WBLOCK", "wblock", "Block schreiben"),
    ("ZUORDNEN", "xattach", "Externe Referenz zuordnen"),
    ("XREF", "xref", "Referenz-Manager"),
    ("XZUSCHNEIDEN", "xclip", "Referenz zuschneiden"),
    ("REFBEARB", "refedit", "Referenz bearbeiten"),
    ("REFSCHLIESSEN", "refclose", "Referenzbearbeitung beenden"),
    ("BILDZUORDNEN", "imageattach", "Bild zuordnen"),
    ("IMPORT", "import", "Importieren"),
    ("PDFIMPORT", "pdfimport", "PDF importieren"),
    ("EXPORT", "export", "Exportieren"),
    ("EXPORTPDF", "exportpdf", "Als PDF exportieren"),
    ("PLOT", "plot", "Plotten"),
    ("SEITENEINR", "pagesetup", "Seiteneinrichtung"),
    ("VORANSICHT", "preview", "Plotvoransicht"),
    ("VERÖFFENTLICHEN", "publish", "Stapelplot"),
    ("PLOTTERMANAGER", "plottermanager", "Plotter-Manager"),
    ("STILMANAGER", "stylesmanager", "Plotstil-Manager"),
    ("LAYOUT", "layout", "Layout"),
    ("AFENSTER", "vports", "Ansichtsfenster"),
    ("MANSFEN", "mview", "Ansichtsfenster im Layout"),
    ("BKS", "ucs", "Benutzerkoordinatensystem"),
    ("ANSICHT", "view", "Benannte Ansichten"),
    ("NEUZEICH", "redraw", "Neu zeichnen"),
    ("REGENALL", "regenall", "Alles regenerieren"),
    ("LAYER", "layer", "Layer-Manager"),
    ("LAYAKT", "laycur", "Auf aktuellen Layer ändern"),
    ("LAYISO", "layiso", "Layer isolieren"),
    ("LAYFRIER", "layfrz", "Layer frieren"),
    ("LAYAUS", "layoff", "Layer ausschalten"),
    ("LAYSPERR", "laylck", "Layer sperren"),
    ("LAYENTSP", "layulk", "Layer entsperren"),
    ("LAYZUS", "laymrg", "Layer zusammenführen"),
    ("LAYLÖSCH", "laydel", "Layer löschen"),
    ("FARBE", "color", "Farbe"),
    ("LINIENTP", "linetype", "Linientyp"),
    ("LTFAKTOR", "ltscale", "Linientypfaktor"),
    ("LINIENST", "lweight", "Linienstärke"),
    ("EINHEIT", "units", "Einheiten"),
    ("LIMITEN", "limits", "Limiten"),
    ("ZEICHEINST", "dsettings", "Zeichenhilfen"),
    ("OPTIONEN", "options", "Optionen"),
    ("PUNKTSTIL", "ddptype", "Punktstil"),
    ("UMBENENN", "rename", "Umbenennen"),
    ("BEREINIG", "purge", "Bereinigen"),
    ("PRÜFUNG", "audit", "Prüfen"),
    ("WIEDERHERST", "recover", "Wiederherstellen"),
    ("VERGLEICHEN", "compare", "Zeichnungen vergleichen"),
    ("DATENEXTRAKT", "dataextraction", "Datenextraktion"),
    ("DATENVERKN", "datalink", "Datenverknüpfung"),
    ("ZÄHLEN", "count", "Zählen"),
    ("SUCHEN", "find", "Suchen und Ersetzen"),
    ("SAUSWAHL", "qselect", "Schnellauswahl"),
    ("ISOLIEREN", "isolateobjects", "Objekte isolieren"),
    ("VERBERGEN", "hideobjects", "Objekte ausblenden"),
    ("MASSEIG", "massprop", "Masseneigenschaften"),
    ("RADIUS", "radius.measure", "Radius messen"),
    ("WINKEL", "angle.measure", "Winkel messen"),
    ("STATUS", "status", "Status"),
    ("ZEIT", "time", "Zeit"),
    ("SETVAR", "setvar", "Systemvariable"),
    ("SKRIPT", "script", "Skript ausführen"),
    ("APPLOAD", "appload", "Anwendung laden"),
    ("AUTOBED", "autoconstrain", "Automatische Bedingungen"),
    ("PARAMETER", "parameters", "Parameter-Manager"),
    ("BEDLÖSCH", "delconstraint", "Bedingungen löschen"),
    ("AUSSCHNEIDEN", "cutclip", "Ausschneiden"),
    ("MITTELMARKE", "centermark", "Mittelpunktmarke"),
    // Express Tools and the other commands added in step 2
    ("TGROSS", "tcase", "Groß-/Kleinschreibung"),
    ("TNUMMER", "tcount", "Automatisch nummerieren"),
    ("TDREHEN", "torient", "Text lesbar drehen"),
    ("TEXTSKAL", "scaletext", "Text skalieren"),
    ("TEXTAUSR", "justifytext", "Textausrichtung ändern"),
    ("TEXTBÜNDIG", "textalign", "Texte bündig ausrichten"),
    ("TEXTMASKE", "textmask", "Text maskieren"),
    ("TEXTDEMASK", "textunmask", "Maskierung entfernen"),
    ("TRAHMEN", "tcircle", "Text einrahmen"),
    ("BOGENTEXT", "arctext", "Text am Bogen"),
    ("TEXTZERL", "txtexp", "Text in Geometrie zerlegen"),
    ("ATTEXPORT", "attout", "Attribute exportieren"),
    ("ATTIMPORT", "attin", "Attribute importieren"),
    ("ATTGLOBAL", "gatte", "Attributwert global ändern"),
    ("BLOCKZÄHL", "bcount", "Blöcke zählen"),
    ("BLOCKSKAL", "bscale", "Blockreferenzen skalieren"),
    ("LAYKOPIE", "copytolayer", "Auf anderen Layer kopieren"),
    ("LAYUMSETZ", "laytrans", "Layer umsetzen"),
    ("LAYDURCH", "laywalk", "Layerdurchgang"),
    ("VONLAYER", "setbylayer", "Auf VonLayer setzen"),
    ("FELD", "field", "Feld"),
    ("FELDAKT", "updatefield", "Felder aktualisieren"),
    ("HYPERLINK", "hyperlink", "Hyperlink"),
    ("URLS", "showurls", "Hyperlinks anzeigen"),
    ("FILTER", "filter", "Filter"),
    ("SCHWERPKT", "gcen", "Geometrischer Schwerpunkt"),
    ("SUPERSCHRAFF", "superhatch", "Superschraffur"),
    ("BEMMITTE", "dimcenter", "Mittelpunktmarke (DIMCEN)"),
    ("BEMAKT", "dimupdate", "Auf aktuellen Bemaßungsstil setzen"),
    ("DRSICHT", "plan", "Draufsicht"),
    ("WEITERGEBEN", "etransmit", "eTransmit"),
    ("QUADER", "box", "Quader"),
    ("KEIL", "wedge", "Keil"),
    ("ZYLINDER", "cylinder", "Zylinder"),
    ("KEGEL", "cone", "Kegel"),
    ("KUGEL", "sphere", "Kugel"),
    ("TORUS", "torus", "Torus"),
    ("PYRAMIDE", "pyramid", "Pyramide"),
    ("EXTRUSION", "extrude", "Extrusion"),
    ("DRÜCKZIEHEN", "presspull", "Drücken/Ziehen"),
    ("ROTATION", "revolve", "Rotation"),
    ("SWEEP", "sweep", "Sweep"),
    ("ANHEBEN", "loft", "Anheben (Loft)"),
    ("KAPPEN", "slice", "Kappen"),
    ("QUERSCHNITT", "section", "Querschnitt"),
    ("ABRUNDENKANTE", "filletedge", "Kanten abrunden"),
    ("FASEKANTE", "chamferedge", "Kanten fasen"),
    ("ÜBERLAG", "interfere", "Überlagerung prüfen"),
    ("XKANTEN", "xedges", "Kanten extrahieren"),
    ("FLACHSCHNAPP", "flatshot", "Flachschnappschuss"),
    ("KONVINVOLK", "convtosolid", "In Volumenkörper konvertieren"),
    ("STLAUSG", "stlout", "STL-Export"),
    ("3DSCHIEB", "3dmove", "3D-Schieben"),
    ("3DDREHEN", "3drotate", "3D-Drehen"),
    ("DREHEN3D", "rotate3d", "Drehen 3D (Achse)"),
    ("3DSKALIEREN", "3dscale", "3D-Skalieren"),
    ("SPIEGELN3D", "mirror3d", "3D-Spiegeln"),
    ("3DREIHE", "3darray", "3D-Reihe"),
];

/// Short forms of German AutoCAD. The third entry is the engine's own meaning of the letters
/// that the German one replaces ("" when it has none).
const ALIASES: &[(&str, &str, &str)] = &[
    ("K", "circle", ""),
    ("B", "arc", "block"),
    ("RE", "rectang", "regen"),
    ("KL", "xline", ""),
    ("KO", "copy", ""),
    ("LÖ", "erase", ""),
    ("DH", "rotate", ""),
    ("VA", "scale", ""),
    ("SP", "mirror", ""),
    ("STR", "stretch", ""),
    ("VS", "offset", ""),
    ("SU", "trim", "subtract"),
    ("DE", "extend", ""),
    ("AB", "fillet", ""),
    ("FA", "chamfer", ""),
    ("UR", "explode", ""),
    ("RH", "array", ""),
];

/// The engine command for a typed command name: a German name or short form, else the text as
/// typed (the engine's own names and short aliases such as `L`, `C`, `TR` keep working). Aliases
/// the user made (ALIASEDIT) win over the German short forms.
pub fn command(typed: &str) -> String {
    let t = typed.trim();
    let up = t.to_uppercase();
    if let Some((_, id, replaced)) = ALIASES.iter().find(|(de, _, _)| *de == up) {
        let engine = super::engine::cmd::resolve_alias(t);
        if engine == t.to_ascii_lowercase() || engine == *replaced {
            return (*id).to_string();
        }
    }
    COMMANDS.iter().find(|(de, _, _)| *de == up).map_or_else(|| t.to_string(), |(_, id, _)| (*id).to_string())
}

/// The German label of an engine command id, if SolidWork names it.
pub fn command_label(id: &str) -> Option<&'static str> {
    COMMANDS.iter().find(|(_, i, _)| *i == id).map(|(_, _, l)| *l)
}

/// German name → command id pairs whose German name starts with `prefix` (for completion).
pub fn complete(prefix: &str) -> Vec<(&'static str, &'static str)> {
    let up = prefix.trim().to_uppercase();
    if up.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<(&str, &str)> = COMMANDS.iter().filter(|(de, _, _)| de.starts_with(&up) && de.len() > 1).map(|(de, _, l)| (*de, *l)).collect();
    out.dedup_by_key(|(_, l)| *l);
    out
}

/// Prompt messages, English (as the engine asks) → German.
const PROMPTS: &[(&str, &str)] = &[
    ("Command", "Befehl"),
    ("Specify first point", "Ersten Punkt angeben"),
    ("Specify next point", "Nächsten Punkt angeben"),
    ("Enter next point", "Nächsten Punkt eingeben"),
    ("Specify second point", "Zweiten Punkt angeben"),
    ("Specify third point", "Dritten Punkt angeben"),
    ("Specify base point", "Basispunkt angeben"),
    ("Specify start point", "Startpunkt angeben"),
    ("Specify start point of polyline", "Startpunkt der Polylinie angeben"),
    ("Specify endpoint of line", "Endpunkt der Linie angeben"),
    ("Specify length of line", "Länge der Linie angeben"),
    ("Specify a point", "Punkt angeben"),
    ("Specify point", "Punkt angeben"),
    ("Select objects", "Objekte wählen"),
    ("Select objects or", "Objekte wählen oder"),
    ("Select object", "Objekt wählen"),
    ("Select first object", "Erstes Objekt wählen"),
    ("Select second object", "Zweites Objekt wählen"),
    ("Select first line", "Erste Linie wählen"),
    ("Select second line", "Zweite Linie wählen"),
    ("Select polyline", "Polylinie wählen"),
    ("Select arc or circle", "Bogen oder Kreis wählen"),
    ("Select arc, circle, line", "Bogen, Kreis oder Linie wählen"),
    ("Select hatch object", "Schraffur wählen"),
    ("Select dimension", "Bemaßung wählen"),
    ("Select base dimension", "Basisbemaßung wählen"),
    ("Select continued dimension", "Fortzusetzende Bemaßung wählen"),
    ("Select point", "Punkt wählen"),
    ("Select second point", "Zweiten Punkt wählen"),
    ("Select object to trim or shift-select to extend", "Zu stutzendes Objekt wählen (Umschalt: dehnen)"),
    ("Select object to extend or shift-select to trim", "Zu dehnendes Objekt wählen (Umschalt: stutzen)"),
    ("Select object to offset", "Zu versetzendes Objekt wählen"),
    ("Select object to offset or", "Zu versetzendes Objekt wählen oder"),
    ("Select cutting edges", "Schnittkanten wählen"),
    ("Select boundary edges", "Grenzkanten wählen"),
    ("Select at least two objects to join.", "Mindestens zwei Objekte zum Verbinden wählen."),
    ("Enter an option", "Option wählen"),
    ("Enter option", "Option wählen"),
    ("Enter value", "Wert eingeben"),
    ("Enter Yes or No.", "Ja oder Nein eingeben."),
    ("Specify opposite corner", "Gegenüberliegende Ecke angeben"),
    ("Specify first corner", "Erste Ecke angeben"),
    ("Specify first corner point", "Ersten Eckpunkt angeben"),
    ("Specify other corner point", "Anderen Eckpunkt angeben"),
    ("Specify center point for rectangle", "Mittelpunkt des Rechtecks angeben"),
    ("Specify length for rectangles", "Länge der Rechtecke angeben"),
    ("Specify width for rectangles", "Breite der Rechtecke angeben"),
    ("Specify fillet radius for rectangles", "Rundungsradius der Rechtecke angeben"),
    ("Specify first chamfer distance for rectangles", "Ersten Fasenabstand der Rechtecke angeben"),
    ("Specify second chamfer distance for rectangles", "Zweiten Fasenabstand der Rechtecke angeben"),
    ("Specify rotation angle", "Drehwinkel angeben"),
    ("Specify reference angle", "Bezugswinkel angeben"),
    ("Specify the reference angle", "Bezugswinkel angeben"),
    ("Specify new angle", "Neuen Winkel angeben"),
    ("Specify the new angle", "Neuen Winkel angeben"),
    ("Specify center point for circle", "Mittelpunkt des Kreises angeben"),
    ("Specify radius of circle", "Radius des Kreises angeben"),
    ("Specify diameter of circle", "Durchmesser des Kreises angeben"),
    ("Specify first point on circle", "Ersten Punkt auf dem Kreis angeben"),
    ("Specify second point on circle", "Zweiten Punkt auf dem Kreis angeben"),
    ("Specify third point on circle", "Dritten Punkt auf dem Kreis angeben"),
    ("Specify first end point of circle's diameter", "Ersten Endpunkt des Kreisdurchmessers angeben"),
    ("Specify second end point of circle's diameter", "Zweiten Endpunkt des Kreisdurchmessers angeben"),
    ("Specify point on object for first tangent of circle", "Punkt für die erste Tangente angeben"),
    ("Specify point on object for second tangent of circle", "Punkt für die zweite Tangente angeben"),
    ("Specify start point of arc", "Startpunkt des Bogens angeben"),
    ("Specify second point of arc", "Zweiten Punkt des Bogens angeben"),
    ("Specify second point on arc", "Zweiten Punkt auf dem Bogen angeben"),
    ("Specify end point of arc", "Endpunkt des Bogens angeben"),
    ("Specify endpoint of arc", "Endpunkt des Bogens angeben"),
    ("Specify end point of arc (hold Ctrl to switch direction)", "Endpunkt des Bogens angeben (Ctrl: Richtung wechseln)"),
    ("Specify center point of arc", "Mittelpunkt des Bogens angeben"),
    ("Specify radius of arc", "Radius des Bogens angeben"),
    ("Specify included angle", "Eingeschlossenen Winkel angeben"),
    ("Specify included angle for arc", "Eingeschlossenen Winkel des Bogens angeben"),
    ("Specify length of chord", "Sehnenlänge angeben"),
    ("Specify tangent direction for the start point of arc", "Tangentenrichtung am Bogenanfang angeben"),
    ("Specify axis endpoint of ellipse", "Achsenendpunkt der Ellipse angeben"),
    ("Specify other endpoint of axis", "Anderen Endpunkt der Achse angeben"),
    ("Specify distance to other axis", "Abstand zur anderen Achse angeben"),
    ("Specify center of ellipse", "Mittelpunkt der Ellipse angeben"),
    ("Specify rotation around major axis", "Drehung um die Hauptachse angeben"),
    ("Specify start angle", "Startwinkel angeben"),
    ("Specify end angle", "Endwinkel angeben"),
    ("Enter number of sides", "Anzahl der Seiten eingeben"),
    ("Specify center of polygon", "Mittelpunkt des Polygons angeben"),
    ("Specify radius of circle", "Radius des Kreises angeben"),
    ("Specify first endpoint of edge", "Ersten Endpunkt der Kante angeben"),
    ("Specify second endpoint of edge", "Zweiten Endpunkt der Kante angeben"),
    ("Specify inside diameter of donut", "Innendurchmesser des Rings angeben"),
    ("Specify outside diameter of donut", "Außendurchmesser des Rings angeben"),
    ("Specify center of donut", "Mittelpunkt des Rings angeben"),
    ("Specify through point", "Durchgangspunkt angeben"),
    ("Specify fit point", "Anpassungspunkt angeben"),
    ("Specify start tangent", "Starttangente angeben"),
    ("Specify end tangent", "Endtangente angeben"),
    ("Specify second point or <use first point as displacement>", "Zweiten Punkt angeben oder <ersten Punkt als Verschiebung>"),
    ("Specify displacement", "Verschiebung angeben"),
    ("Specify scale factor", "Skalierfaktor angeben"),
    ("Specify reference length", "Bezugslänge angeben"),
    ("Specify new length", "Neue Länge angeben"),
    ("Specify first point of mirror line", "Ersten Punkt der Spiegelachse angeben"),
    ("Specify second point of mirror line", "Zweiten Punkt der Spiegelachse angeben"),
    ("Erase source objects?", "Quellobjekte löschen?"),
    ("Specify offset distance", "Abstand angeben"),
    ("Specify point on side to offset", "Punkt auf der Versatzseite angeben"),
    ("Specify side to offset", "Versatzseite angeben"),
    ("Specify fillet radius", "Rundungsradius angeben"),
    ("Specify first chamfer distance", "Ersten Fasenabstand angeben"),
    ("Specify second chamfer distance", "Zweiten Fasenabstand angeben"),
    ("Specify first break point", "Ersten Bruchpunkt angeben"),
    ("Specify second break point", "Zweiten Bruchpunkt angeben"),
    ("Specify first fence point", "Ersten Zaunpunkt angeben"),
    ("Specify next fence point", "Nächsten Zaunpunkt angeben"),
    ("Specify the side to trim on", "Seite zum Stutzen angeben"),
    ("Pick internal point", "Internen Punkt wählen"),
    ("Enter a pattern name", "Musternamen eingeben"),
    ("Specify a scale for the hatch pattern", "Maßstab des Schraffurmusters angeben"),
    ("Specify an angle for the hatch pattern", "Winkel des Schraffurmusters angeben"),
    ("Specify the pattern origin", "Musterursprung angeben"),
    ("Specify first extension line origin", "Ursprung der ersten Hilfslinie angeben"),
    ("Specify second extension line origin", "Ursprung der zweiten Hilfslinie angeben"),
    ("Specify dimension line location", "Lage der Maßlinie angeben"),
    ("Specify dimension arc line location", "Lage des Maßbogens angeben"),
    ("Specify second extension line origin or", "Ursprung der zweiten Hilfslinie angeben oder"),
    ("Select arc, circle, line, or", "Bogen, Kreis oder Linie wählen oder"),
    ("Specify angle vertex", "Scheitelpunkt angeben"),
    ("Specify first angle endpoint", "Ersten Winkelendpunkt angeben"),
    ("Specify second angle endpoint", "Zweiten Winkelendpunkt angeben"),
    ("Enter dimension text", "Maßtext eingeben"),
    ("Specify angle of dimension text", "Winkel des Maßtexts angeben"),
    ("Specify angle for dimension text", "Winkel des Maßtexts angeben"),
    ("Specify start point of text", "Startpunkt des Texts angeben"),
    ("Specify height", "Höhe angeben"),
    ("Specify rotation angle of text", "Drehwinkel des Texts angeben"),
    ("Enter text", "Text eingeben"),
    ("Specify location of the text", "Lage des Texts angeben"),
    ("Specify leader arrowhead location", "Lage der Pfeilspitze angeben"),
    ("Specify leader landing location", "Lage der Anschlusslinie angeben"),
    ("Specify leader endpoint", "Endpunkt der Führungslinie angeben"),
    ("Specify insertion point", "Einfügepunkt angeben"),
    ("Specify insertion base point", "Einfügebasispunkt angeben"),
    ("Enter block name", "Blocknamen eingeben"),
    ("Specify new width for all segments", "Neue Breite für alle Segmente angeben"),
    ("Specify starting width", "Startbreite angeben"),
    ("Specify ending width", "Endbreite angeben"),
    ("Specify starting half-width", "Halbe Startbreite angeben"),
    ("Specify ending half-width", "Halbe Endbreite angeben"),
    ("Enter the number of rows", "Anzahl der Zeilen eingeben"),
    ("Enter the number of columns", "Anzahl der Spalten eingeben"),
    ("Specify center point of array", "Mittelpunkt der Reihe angeben"),
    ("Enter number of items", "Anzahl der Elemente eingeben"),
    ("Specify the angle to fill (+=ccw, -=cw)", "Auszufüllenden Winkel angeben (+ = gegen Uhrzeigersinn)"),
    ("Specify new location", "Neue Position angeben"),
    ("Specify stretch point", "Streckpunkt angeben"),
    ("Specify move point", "Schiebepunkt angeben"),
    ("Specify rotation angle or", "Drehwinkel angeben oder"),
    ("Specify scale factor or", "Skalierfaktor angeben oder"),
    ("Specify second point", "Zweiten Punkt angeben"),
    ("Specify window", "Fenster angeben"),
    ("Specify corner of window, enter a scale factor (nX or nXP), or", "Fensterecke angeben, Faktor (nX oder nXP) eingeben oder"),
    ("Specify center point", "Mittelpunkt angeben"),
    ("Enter magnification or height", "Vergrößerung oder Höhe eingeben"),
    ("Press Esc or Enter to exit, or right-click to display shortcut menu.", "Esc oder Eingabe zum Beenden."),
    ("Enter new layer name", "Neuen Layernamen eingeben"),
    ("Select source object", "Quellobjekt wählen"),
    ("Select destination object(s)", "Zielobjekte wählen"),
    ("Select case", "Schreibweise wählen"),
    ("Sort selected objects by", "Gewählte Objekte sortieren nach"),
    ("Starting number", "Startnummer"),
    ("Increment", "Schrittweite"),
    ("Placement of numbers in text", "Position der Nummer im Text"),
    ("New absolute rotation <Most readable>", "Neue absolute Drehung <am besten lesbar>"),
    ("Specify new height", "Neue Höhe angeben"),
    ("Enter a justification option", "Ausrichtung wählen"),
    ("Alignment", "Ausrichtung"),
    ("Line spacing <keep>", "Zeilenabstand <beibehalten>"),
    ("Mask offset factor (times the text height)", "Maskenabstand (Faktor der Texthöhe)"),
    ("Distance offset factor (times the text height)", "Abstand (Faktor der Texthöhe)"),
    ("Enclose text with", "Text einrahmen mit"),
    ("Create", "Größe"),
    ("Scale factor", "Skalierfaktor"),
    ("Scale", "Skalieren"),
    ("Attribute tag", "Attributname"),
    ("New value", "Neuer Wert"),
    ("Destination layer name", "Ziel-Layer"),
    ("Displacement <none>", "Verschiebung <keine>"),
    ("Include blocks?", "Blöcke einbeziehen?"),
    ("Enter hyperlink (empty removes it)", "Hyperlink eingeben (leer entfernt ihn)"),
    ("Description", "Beschreibung"),
    ("Filter (e.g. type=circle & layer=Kontur & radius>5)", "Filter (z. B. type=circle & layer=Kontur & radius>5)"),
    ("Place a point at the centroid?", "Punkt im Schwerpunkt setzen?"),
    ("Enter an option", "Option wählen"),
    ("Specify other corner", "Andere Ecke angeben"),
    ("Specify center point of base", "Basismittelpunkt angeben"),
    ("Specify base radius", "Basisradius angeben"),
    ("Specify top radius", "Oberen Radius angeben"),
    ("Specify radius", "Radius angeben"),
    ("Specify tube radius", "Rohrradius angeben"),
    ("Select objects to extrude", "Zu extrudierende Objekte wählen"),
    ("Specify height of extrusion", "Extrusionshöhe angeben"),
    ("Specify angle of taper for extrusion", "Verjüngungswinkel der Extrusion angeben"),
    ("Select extrusion path", "Extrusionspfad wählen"),
    ("Select bounded areas (closed curves)", "Begrenzte Bereiche wählen (geschlossene Kurven)"),
    ("Specify extrusion height", "Extrusionshöhe angeben"),
    ("Select objects to revolve", "Zu rotierende Objekte wählen"),
    ("Specify axis start point", "Startpunkt der Achse angeben"),
    ("Select an object", "Ein Objekt wählen"),
    ("Specify axis endpoint", "Endpunkt der Achse angeben"),
    ("Specify angle of revolution", "Rotationswinkel angeben"),
    ("Select objects to sweep", "Objekte für Sweep wählen"),
    ("Select sweep path", "Sweep-Pfad wählen"),
    ("Select cross sections in lofting order", "Querschnitte in Anhebereihenfolge wählen"),
    ("Select objects to slice", "Zu kappende Objekte wählen"),
    ("Specify start point of slicing plane", "Startpunkt der Schnittebene angeben"),
    ("Specify second point on plane", "Zweiten Punkt auf der Ebene angeben"),
    ("Specify a point on the XY-plane", "Punkt auf der XY-Ebene angeben"),
    ("Specify a point on the YZ-plane", "Punkt auf der YZ-Ebene angeben"),
    ("Specify a point on the ZX-plane", "Punkt auf der ZX-Ebene angeben"),
    ("Specify first point on plane", "Ersten Punkt auf der Ebene angeben"),
    ("Specify third point on plane", "Dritten Punkt auf der Ebene angeben"),
    ("Specify a point on desired side", "Punkt auf der gewünschten Seite angeben"),
    ("Specify first point on Section plane", "Ersten Punkt der Schnittebene angeben"),
    ("Select a 3D solid", "Einen 3D-Volumenkörper wählen"),
    ("Enter fillet radius", "Rundungsradius eingeben"),
    ("Select an edge (Enter to finish)", "Kante wählen (Eingabe beendet)"),
    ("Specify distance", "Abstand angeben"),
    ("Select first set of objects", "Ersten Objektsatz wählen"),
    ("Create interference objects?", "Überlagerungsobjekte erstellen?"),
    ("View direction", "Blickrichtung"),
    ("Enter STL file name", "STL-Dateiname eingeben"),
    ("Pick a rotation axis", "Drehachse wählen"),
    ("Specify angle start point or type an angle", "Winkel eingeben"),
    ("Specify first point on axis", "Ersten Punkt auf der Achse angeben"),
    ("Specify second point on axis", "Zweiten Punkt auf der Achse angeben"),
    ("Specify a point on the axis", "Punkt auf der Achse angeben"),
    ("Specify first point of mirror plane (3 points)", "Ersten Punkt der Spiegelebene angeben (3 Punkte)"),
    ("Specify second point on mirror plane", "Zweiten Punkt der Spiegelebene angeben"),
    ("Specify third point on mirror plane", "Dritten Punkt der Spiegelebene angeben"),
    ("Specify point on plane", "Punkt auf der Ebene angeben"),
    ("Delete source objects?", "Quellobjekte löschen?"),
    ("Enter the type of array", "Reihentyp eingeben"),
    ("Enter the number of rows (---)", "Anzahl der Zeilen eingeben (---)"),
    ("Enter the number of columns (|||)", "Anzahl der Spalten eingeben (|||)"),
    ("Enter the number of levels (...)", "Anzahl der Ebenen eingeben (...)"),
    ("Specify the distance between rows (---)", "Abstand zwischen den Zeilen angeben (---)"),
    ("Specify the distance between columns (|||)", "Abstand zwischen den Spalten angeben (|||)"),
    ("Specify the distance between levels (...)", "Abstand zwischen den Ebenen angeben (...)"),
    ("Enter the number of items in the array", "Anzahl der Elemente der Reihe eingeben"),
    ("Rotate arrayed objects?", "Objekte beim Anordnen drehen?"),
    ("Specify second point on axis of rotation", "Zweiten Punkt auf der Drehachse angeben"),
];

/// Option words, English (as the engine offers them) → German.
const KEYWORDS: &[(&str, &str)] = &[
    ("Sentence", "Satz"),
    ("Lower", "klein"),
    ("Upper", "GROSS"),
    ("Title", "Titel"),
    ("tOggle", "uMkehren"),
    ("Overwrite", "Überschreiben"),
    ("Prefix", "Präfix"),
    ("Suffix", "Suffix"),
    ("Find", "Suchen"),
    ("Relative", "Relativ"),
    ("Absolute", "Absolut"),
    ("Slot", "Langloch"),
    ("Rectangle", "Rechteck"),
    ("Variable", "Variabel"),
    ("Constant", "Konstant"),
    ("World", "Welt"),
    ("Keep", "Behalten"),
    ("Next", "Nächste"),
    ("Circle", "Kreis"),
    ("Middle", "Mittig"),
    ("Undo", "Zurück"),
    ("Close", "Schließen"),
    ("CLose", "Schließen"),
    ("cLose", "Schließen"),
    ("Arc", "Bogen"),
    ("Line", "Linie"),
    ("Length", "Länge"),
    ("Width", "Breite"),
    ("Halfwidth", "Halbbreite"),
    ("Radius", "Radius"),
    ("Diameter", "Durchmesser"),
    ("Center", "Mitte"),
    ("CEnter", "Mitte"),
    ("Angle", "Winkel"),
    ("Direction", "Richtung"),
    ("Second pt", "Zweiter Punkt"),
    ("Through", "Durch Punkt"),
    ("Erase", "Löschen"),
    ("Layer", "Layer"),
    ("Multiple", "Mehrfach"),
    ("Fence", "Zaun"),
    ("cuTting edges", "Schnittkanten"),
    ("Cutting edges", "Schnittkanten"),
    ("Boundary edges", "Grenzkanten"),
    ("mOde", "Modus"),
    ("Crossing", "Kreuzen"),
    ("Window", "Fenster"),
    ("Edge", "Kante"),
    ("eRase", "Löschen"),
    ("Copy", "Kopieren"),
    ("Reference", "Bezug"),
    ("Points", "Punkte"),
    ("Chamfer", "Fase"),
    ("Elevation", "Erhebung"),
    ("Fillet", "Abrunden"),
    ("Thickness", "Objekthöhe"),
    ("Area", "Fläche"),
    ("Dimensions", "Abmessungen"),
    ("Rotation", "Drehung"),
    ("Text", "Text"),
    ("Mtext", "Absatztext"),
    ("Horizontal", "Horizontal"),
    ("Vertical", "Vertikal"),
    ("Rotated", "Gedreht"),
    ("Yes", "Ja"),
    ("No", "Nein"),
    ("Polyline", "Polylinie"),
    ("Trim", "Stutzen"),
    ("No trim", "Nicht stutzen"),
    ("Method", "Methode"),
    ("mEthod", "Methode"),
    ("Distance", "Abstand"),
    ("Object", "Objekt"),
    ("Displacement", "Verschiebung"),
    ("Exit", "Ende"),
    ("eXit", "Ende"),
    ("All", "Alle"),
    ("Previous", "Vorherige"),
    ("Last", "Letzte"),
    ("Add", "Hinzufügen"),
    ("Remove", "Entfernen"),
    ("Delete", "Löschen"),
    ("Select", "Wählen"),
    ("Scale", "Maßstab"),
    ("Extents", "Grenzen"),
    ("Dynamic", "Dynamisch"),
    ("Tangent", "Tangente"),
    ("Ttr (tan tan radius)", "TTR (Tan Tan Radius)"),
    ("2P", "2P"),
    ("3P", "3P"),
    ("Inscribed in circle", "Umkreis"),
    ("Circumscribed about circle", "Inkreis"),
    ("Axis endpoint", "Achsenendpunkt"),
    ("Settings", "Einstellungen"),
    ("seTtings", "Einstellungen"),
    ("Pick points", "Punkte wählen"),
    ("Insert", "Einfügen"),
    ("Mode", "Modus"),
    ("Project", "Projektion"),
    ("Extend", "Dehnen"),
    ("No extend", "Nicht dehnen"),
    ("Style", "Stil"),
    ("STyle", "Stil"),
    ("Justify", "Ausrichten"),
    ("Height", "Höhe"),
    ("Rectangular", "Rechteckig"),
    ("Path", "Pfad"),
    ("Polar", "Polar"),
    ("Rows", "Zeilen"),
    ("Columns", "Spalten"),
    ("Items", "Elemente"),
    ("Associative", "Assoziativ"),
    ("ASsociative", "Assoziativ"),
    ("Base point", "Basispunkt"),
    ("Basepoint", "Basispunkt"),
    ("Base", "Basis"),
    ("Spline", "Spline"),
    ("Fit", "Anpassen"),
    ("Join", "Verbinden"),
    ("Decurve", "Kurve löschen"),
    ("Edit vertex", "Scheitelpunkt bearbeiten"),
    ("Open", "Öffnen"),
    ("Reverse", "Umkehren"),
    ("Partial", "Teilweise"),
    ("Total", "Gesamt"),
    ("Percent", "Prozent"),
    ("DElta", "Differenz"),
    ("Offset", "Versatz"),
    ("Right", "Rechts"),
    ("Left", "Links"),
    ("Top", "Oben"),
    ("Bottom", "Unten"),
    ("Options", "Optionen"),
    ("Current", "Aktuell"),
    ("ON", "EIN"),
    ("OFF", "AUS"),
    ("None", "Keine"),
    ("New", "Neu"),
    ("Name", "Name"),
    ("Single", "Einzeln"),
    ("Ordinate", "Koordinate"),
    ("Baseline", "Basislinie"),
    ("Continue", "Weiter"),
    ("Angular", "Winkel"),
    ("Rotate", "Drehen"),
    ("Move", "Schieben"),
    ("Mirror", "Spiegeln"),
    ("Stretch", "Strecken"),
    ("Window", "Fenster"),
    ("Real time", "Echtzeit"),
    ("Real Time", "Echtzeit"),
    ("Format", "Format"),
    ("Solid", "Füllung"),
    ("User defined", "Benutzerdefiniert"),
    ("Sides", "Seiten"),
    ("Taper angle", "Verjüngungswinkel"),
    ("Xaxis", "Xachse"),
    ("Yaxis", "Yachse"),
    ("Zaxis", "Zachse"),
    ("3points", "3Punkte"),
    ("Both", "Beide"),
    ("Front", "Vorne"),
    ("Back", "Hinten"),
    ("SEiso", "SOiso"),
    ("SWiso", "SWiso"),
    ("NEiso", "NOiso"),
    ("NWiso", "NWiso"),
];

/// The German text of a prompt message, as the engine phrased it (with or without a closing ':').
pub fn prompt(message: &str) -> String {
    let m = message.trim();
    let (core, colon) = match m.strip_suffix(':') {
        Some(c) => (c.trim_end(), ":"),
        None => (m, ""),
    };
    match PROMPTS.iter().find(|(en, _)| *en == core) {
        Some((_, de)) => format!("{de}{colon}"),
        None => m.to_string(),
    }
}

/// The German label of an option word.
pub fn keyword(en: &str) -> String {
    KEYWORDS.iter().find(|(e, _)| *e == en).map_or_else(|| en.to_string(), |(_, d)| (*d).to_string())
}

/// What typed text means at a prompt offering `keywords`: a German option (in full, or the
/// beginning of exactly one) becomes the engine's English option; anything else is passed on.
pub fn typed_keyword(typed: &str, keywords: &[String]) -> Option<String> {
    let t = typed.trim().to_lowercase();
    if t.is_empty() {
        return None;
    }
    let de: Vec<(String, &String)> = keywords.iter().map(|k| (keyword(k).to_lowercase(), k)).collect();
    if let Some((_, k)) = de.iter().find(|(d, _)| *d == t) {
        return Some((*k).clone());
    }
    // The engine's own shortcut (the capitals of the English word) wins over a German prefix.
    if keywords.iter().any(|k| k.to_lowercase() == t || shortcut(k).is_some_and(|s| s == t)) {
        return None;
    }
    let starts: Vec<&&String> = de.iter().filter(|(d, _)| d.starts_with(&t)).map(|(_, k)| k).collect();
    (starts.len() == 1).then(|| (**starts[0]).clone())
}

/// The engine's shortcut for an option: its capital letters, lower-cased ("eXit" → "x").
fn shortcut(k: &str) -> Option<String> {
    let s: String = k.chars().filter(|c| c.is_ascii_uppercase() || c.is_ascii_digit()).collect::<String>().to_lowercase();
    (!s.is_empty()).then_some(s)
}

/// Typed coordinates in the German style the rest of SolidWork uses: `x;y` with decimal commas
/// (`12,5;30`) becomes the engine's `12.5,30`; `@dx;dy` likewise. A lone number with a decimal
/// comma (`12,5`) is a number unless `comma_point` (the prompt takes only a point), where `10,20`
/// stays the engine's point. Anything else is unchanged.
pub fn typed_point(typed: &str, comma_point: bool) -> String {
    let t = typed.trim();
    if !t.contains(';') {
        if !comma_point && t.matches(',').count() == 1 && t.replace(',', ".").parse::<f64>().is_ok() {
            return t.replace(',', ".");
        }
        return t.to_string();
    }
    t.split(';').map(|part| part.trim().replace(',', ".")).collect::<Vec<_>>().join(",")
}

/// Whether `t` is a typed coordinate (`10,20`, `10;20`, `@30<45`, `#5,5`, `12,5;7,5`) rather
/// than a number, an option or a command; spaces inside are allowed.
pub fn looks_like_coords(t: &str) -> bool {
    let c: String = t.chars().filter(|c| !c.is_whitespace()).collect();
    if c.is_empty() || !c.chars().all(|ch| ch.is_ascii_digit() || ".,;<@#*+-eE".contains(ch)) {
        return false;
    }
    let body = c.trim_start_matches(['@', '#', '*']);
    let parts: Vec<&str> = if body.contains(';') {
        body.split(';').collect()
    } else if body.contains('<') {
        body.split('<').collect()
    } else {
        body.split(',').collect()
    };
    (2..=3).contains(&parts.len()) && parts.iter().all(|p| p.replace(',', ".").parse::<f64>().is_ok())
}

/// `12,5`: one number with a decimal comma (a value where the prompt also takes a number).
pub fn is_decimal_comma(t: &str) -> bool {
    let c: String = t.chars().filter(|c| !c.is_whitespace()).collect();
    c.matches(',').count() == 1 && !c.contains([';', '<', '@', '#', '*']) && c.replace(',', ".").parse::<f64>().is_ok()
}

/// A typed coordinate made ready for the engine: spaces dropped, and with dynamic input (as in
/// AutoCAD) a point typed after a base point is relative (`30,0` means `@30,0`) unless it starts
/// with `#` (absolute), `@` or `*`.
pub fn coords_for_engine(typed: &str, relative: bool) -> String {
    let c: String = typed.chars().filter(|c| !c.is_whitespace()).collect();
    if let Some(abs) = c.strip_prefix('#') {
        return abs.to_string();
    }
    if relative && !c.starts_with(['@', '*']) {
        return format!("@{c}");
    }
    c
}

/// A number for display with a decimal comma, at most `dp` decimals and no trailing zeros.
pub fn num(v: f64, dp: usize) -> String {
    let s = format!("{v:.dp$}");
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
    let s = if s == "-0" { "0".into() } else { s };
    s.replace('.', ",")
}

/// Engine messages that start with an English phrase SolidWork shows in German.
pub fn message(line: &str) -> String {
    const LINES: &[(&str, &str)] = &[
        ("Command:", "Befehl:"),
        ("*Cancel*", "*Abbruch*"),
        ("Unknown command", "Unbekannter Befehl"),
        ("Nothing to undo", "Nichts zurückzunehmen"),
        ("Nothing to redo", "Nichts wiederherzustellen"),
        ("Select objects:", "Objekte wählen:"),
    ];
    if let Some(id) = line.strip_prefix("Command:") {
        let id = id.trim();
        if let Some(l) = command_label(&id.to_lowercase()) {
            return format!("Befehl: {l}");
        }
    }
    if let Some(rest) = line.strip_prefix("Current settings:") {
        return format!("Aktuelle Einstellungen:{rest}");
    }
    for (en, de) in LINES {
        if let Some(rest) = line.strip_prefix(en) {
            return format!("{de}{rest}");
        }
    }
    line.to_string()
}
