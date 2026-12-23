# Generates docs/CREO_FEATURE_MATRIX.md from the row list below.
import sys
H="https://support.ptc.com/help/creo/creo_pma/r12/usascii/"
def L(path,label=None):
    return f"[{label or path.split('/')[-1].replace('.html','').replace('_',' ')}]({H}{path})"
PM="part_modeling/part_modeling/"
# status keys
S={'OK':'vorhanden und geprüft','P':'vorhanden, Prüfung ausstehend','T':'teilweise implementiert','B':'Backend vorhanden, Oberfläche fehlt','U':'Oberfläche vorhanden, Ausführung fehlt','F':'fehlt','?':'unklar, weitere Untersuchung erforderlich','X':'externe Voraussetzung'}
rows=[]
def r(id,area,fn,sub,ver,lic,src,code,st,lim,acc):
    rows.append((id,area,fn,sub,ver,lic,src,code,S[st],lim,acc))
B="12, Basis"
# ---------------- 1 Modellgrundlagen
A="1 Geometriekern"
r("K-01",A,"Modellgenauigkeit","absolut / relativ, je Teil",B,"Basis",L(PM+"To_Set_Part_Accuracy.html"),"keine Teilgenauigkeit im Datenmodell (`ModelData` ohne Feld); feste Toleranzen im Kern (`topology.rs` `match_surface` 1e-3·Diagonale)","F","Toleranzen sind im Code verteilt, nicht je Modell einstellbar","Genauigkeit je Teil speichern, in Booleschen Operationen/Heilung verwenden; Test: kleine Kante < Genauigkeit wird entfernt, > bleibt")
r("K-02",A,"Einheiten","Einheitensystem wechseln (umrechnen / interpretieren)",B,"Basis","Creo 12 Hilfe *Units* (URL nicht verifiziert)","Modell immer mm (`features.rs` Doku, MCP-Server-Anweisung); Umrechnung nur in `eng::units`","F","kein Einheitenwechsel eines Modells","Teil in Zoll umstellen: Maße umgerechnet oder interpretiert wählbar; Volumen invariant (Umrechnen)")
r("K-03",A,"Exakte Geometrie","Analytische Flächen (Ebene, Zylinder, Kegel, Kugel, Torus) je Flächentag",B,"Basis","—","`TagAllocator::exact` (`kernel/builders.rs`), `kernel::brep`, `model::exact_snap`; Tests `tests/step_exact.rs`, `tests/exact_booleans.rs`","T","Volumenmodell ist Polygon-BSP; exakte Flächen werden nachträglich zugeordnet (KERNEL_ROADMAP Stufe 3 nur 3a/3b)","Boolesche Operation liefert exakte B-rep ohne Polygonumweg für Extrude/Revolve/Bohrung")
r("K-04",A,"NURBS","NURBS-Darstellung und Bearbeitung",B,"Basis","—","`kernel/spline.rs` (2010 Z.), `ssi/fit.rs` kubische B-Splines","T","keine NURBS-Flächenbearbeitung durch den Benutzer; Freiformflächen werden facettiert (README Scope)","NURBS-Fläche anlegen, Kontrollpunkt verschieben, STEP-Export als B_SPLINE_SURFACE")
r("K-05",A,"Getrimmte Flächen","Trimmed faces, pcurves",B,"Basis","—","`ssi/trim.rs`, `ssi/pcurve.rs` (Stufe 2/2b)","T","nur für Schnittkurven/Analyse, nicht als Modellierungsbasis","—")
r("K-06",A,"Mehrere Körper","Körper anlegen, Ziel-Körper je Feature",B,"Basis",L(PM+"About_the_Pattern_Feature.html","(Körperauswahl in Featuredialogen)"),"`BodyDef`/`BodyOp` (`features.rs`), `ModelData::feature_body`, `Regen::bodies`","P","Körperbewusstsein einzelner Features (Rundung, Schale) nicht geprüft","Test: Schale nur auf Körper 2, Körper 1 unverändert")
r("K-07",A,"Quilts","offene/geschlossene Sammelflächen",B,"Basis",L("surfacing/surface/About_Advanced_Surface_Features.html"),"`RegenResult::quilts`, `Typ ▸ Fläche` in Extrude/Revolve/Sweep/Blend; Tests `tests/surface_features.rs`","OK","Quilts sind Polygonnetze","—")
r("K-08",A,"Boolesche Operationen","Vereinigen/Subtrahieren/Schneiden",B,"Basis","—","`kernel/csg.rs`, `kernel/brep/boolean.rs`; Tests `tests/brep_boolean.rs`","OK","Polygon-CSG mit Fallback","—")
r("K-09",A,"Geometrieheilung","kleine Kanten, Splitterflächen, Spalte",B,"Basis","—","`model::flex::open_edges` (Diagnose), Stufe 4 der Kernel-Roadmap offen","F","Heilung nur diagnostisch","Stufe 4 KERNEL_ROADMAP; Test: Splitterfläche < Genauigkeit verschwindet nach Boolescher Operation")
r("K-10",A,"Stabile Flächen-/Kantenidentität","Referenzen nach Änderung vorgeschalteter Maße, Unterdrücken, Löschen",B,"Basis",L(PM+"About_Datum_Planes.html","(Referenzkonzept; Eltern/Kind)"),"`FaceRef`/`EdgeRef` (`kernel/topology.rs`) mit `owner`/`owners` und **neu** Erzeugerschlüssel `key`/`keys` (`TagAllocator::key`, `key_entity` in `kernel/builders.rs`; Profil-Seitenflächen je Skizzenelement, Deckflächen Anfang/Ende; **neu** Rundungs-/Fasenflächen `KEY_ROUND`/`KEY_CHAMFER` aus Eigentümer+Schlüssel der beiden Kantenflächen (`regen::edge_gen_key`, auch im exakten B-rep-Pfad), Schalenwände bekommen eigene Tags der Schale mit `KEY_SHELL` aus der Ausgangsfläche (`Regen::retag_offset`)); `Topology::match_ref` (Eigentümer+Schlüssel vor Lage), `match_chain`, `match_surface_ref` (**neu** mit Schlüsselvorrang bei gekrümmten Flächen); `Regen::missing_ref_owners`; Tests `tests/reference_owners.rs` (9), `tests/topological_naming.rs` (3), `tests/generator_keys_round_shell.rs` (3)","T","keine Schlüssel für Flächen aus Booleschen Splits, Formschrägen, Zug-/Verbund-KEs und Übergangs-Eckblends; Referenzen aus älteren Dateien auf Schaleninnenflächen tragen noch den Eigentümer des Ausgangs-KE und werden beim Öffnen nicht umgeschrieben; alte Dateien werden beim Öffnen verankert (`regen::anchor_references`)","Kindfeature meldet „Referenz fehlt“ ✔; zwei Deckflächen desselben Profils mit gleicher Normale bleiben nach Maßänderung unterscheidbar ✔ (G-004); zwei gleich orientierte Rundungen eines KE: Achse folgt nach Maßänderung ihrer Rundung (78, 8), ohne Schlüssel die falsche (18, 28) ✔; Schalenboden gehört der Schale, Klotz folgt bei Dicke 2 → 4, unterdrückte Schale → Fehler statt Fehlbindung ✔")
r("K-11",A,"Darstellung vs. Geometrie","Tessellation getrennt von maßgeblicher Geometrie",B,"Basis","—","Masseneigenschaften exakt auf analytischen Flächen (`model::massprops`)","T","Zeichnungsansichten zeigen Facettensilhouetten (README Scope)","—")
# ---------------- 2 Bezugselemente
A="2 Bezugselemente"
r("D-01",A,"Bezugsebene","Versatz zu Ebene/planarer Fläche",B,"Basis",L(PM+"To_Create_an_Offset_Datum_Plane.html"),"`PlaneKind::Offset` → `Regen::apply` (`regen.rs`, DatumPlane-Zweig); UI `featuretab.rs`","P","—","Test vorhanden? (nicht gefunden) → Test ergänzen")
r("D-02",A,"Bezugsebene","Winkel um Achse zu Ebene",B,"Basis",L(PM+"To_Create_a_Datum_Plane_with_an_Angular_Offset.html"),"`PlaneKind::Angle` (Achse = `AxisRef`)","P","Achse nur Bezugsachse/Weltachse, keine Kante","—")
r("D-03",A,"Bezugsebene","Durch drei Punkte",B,"Basis",L(PM+"About_Datum_Planes.html"),"**neu** `PlaneKind::ThreePoints` + `DatumPlaneDef::points`; `Regen::apply` (DatumPlane-Zweig), `Regen::datum_point`; Dialog `featuretab.rs`, Auswahl `app/mod.rs` (Points); MCP `add_datum_plane kind=three_points`; Tests `tests/datum_planes.rs`","OK","Punkte nur als Bezugspunkt-Features (keine Eckpunkte/Kantenpunkte); Dialogbedienung nicht automatisiert getestet","Ebene durch 3 Punkte exakt ✔; Punkt verschieben → Ebene folgt ✔; kollinear → Fehler ✔; unterdrückter Punkt → Fehler ✔")
r("D-04",A,"Bezugsebene","Mittelebene / Winkelhalbierende 1/2",B,"Basis",L(PM+"To_Create_a_Datum_Plane_Midplane_Between_Two_References.html"),"**neu** `PlaneKind::Midplane` + `reference2`; `regen::midplane`; Dialog/Auswahl wie D-03; MCP `kind=midplane`; Tests `tests/datum_planes.rs`","OK","Referenzen nur Ebenen/planare Flächen (Creo erlaubt auch Achsen, Punkte, KS)","Mitte zweier Flächen, folgt Tiefenänderung ✔; Winkelhalbierende FRONT/TOP exakt ✔")
r("D-05",A,"Bezugsebene","Tangential an Zylinder/Kegel",B,"Basis",L(PM+"About_Creating_a_Datum_Plane_Tangent_to.html"),"**neu** `PlaneKind::Tangent` + `DatumPlaneDef::face`; `Regen::cylinder` (exakte Zylinderfläche des Tags, sonst Achsenausgleich); Dialog/Auswahl (`featuretab.rs`, `app/mod.rs` Faces); MCP `add_datum_plane kind=tangent face=…`; Test `tests/datum_axes_points.rs::plane_tangent_to_a_cylinder_parallel_to_a_reference`","OK","nur „tangential + parallel zu Ebene“; tangential durch Achse/Punkt/Kante und an Kegel mit Winkel fehlen","x = 11 / umgekehrt x = −1 / z = 6 exakt ✔; Radius 6 → 9 → x = 14 ✔; Referenz quer zur Achse → Fehler ✔")
r("D-06",A,"Bezugsebene","Normal zu Achse (durch Punkt); parallel durch Punkt",B,"Basis",L(PM+"About_Datum_Planes.html"),"**neu** `PlaneKind::NormalToAxis`, `ParallelThroughPoint`; Tests `tests/datum_planes.rs`","OK","normal zu **Kurve** (nicht gerader Kante) fehlt weiterhin","y = 7 durch Punkt ✔; parallel RECHTS durch Punkt x = 3, Umkehren ✔")
r("D-07",A,"Bezugsachse","Schnitt zweier Ebenen",B,"Basis",L(PM+"To_Create_Datum_Axis_Selecting_Curve_Edge.html","Datum-Axis-Themen"),"`AxisKind::TwoPlanes`","P","—","—")
r("D-08",A,"Bezugsachse","Normal zu Ebene an x/y",B,"Basis","s. D-07","`AxisKind::Normal`","P","—","—")
r("D-09",A,"Bezugsachse","Durch Kante, zwei Punkte, Zylinderachse",B,"Basis",L(PM+"To_Create_Datum_Axis_Selecting_Curve_Edge.html"),"**neu** `AxisKind::{TwoPoints, Edge, Surface}` + `DatumAxisDef::{points, edge, face}`; `regen::chain_shape` (gerade/Kreis), `Regen::cylinder`; Dialog `featuretab.rs`, Auswahl `app/mod.rs`; Tests `tests/datum_axes_points.rs` (2)","OK","Achse normal zu Fläche durch Punkt, tangential an Kurve fehlen; MCP nur über `add_feature_json`","Achse (0,0,0)–(3,4,0) Richtung (0,6;0,8) ✔; Kantenachse bleibt nach Tiefenänderung dieselbe Gerade ✔; Zylinder-/Kreiskantenachse durch x = 5 ✔; ebene Fläche → Fehler ✔")
r("D-10",A,"Bezugspunkt","Kartesische Koordinaten",B,"Basis",L(PM+"About_the_General_Datum_Point_User_Interface.html"),"`DatumPointDef {x,y,z}` + **neu** `csys`, `coord`; Test `tests/datum_axes_points.rs::offset_points_in_cartesian_cylindrical_and_spherical_coordinates`","OK","—","Punkt in gedrehtem KS = Ursprung + x-Achse ✔; KS unterdrückt → Fehler ✔")
r("D-11",A,"Bezugspunkt","Auf Kurve (Verhältnis/Länge), auf Fläche, Schnitt, Versatz",B,"Basis",L(PM+"About_the_General_Datum_Point_User_Interface.html"),"**neu** `PointKind::{OnEdge, AxisPlane}`; `regen::point_on_chain` (Gerade/Kreisbogen exakt, sonst Polylinie); Tests `tests/datum_axes_points.rs` (3)","T","Punkt auf Fläche, Kurvenschnitt, Versatz von Punkt, Mittelpunkt fehlen; Kantenrichtung („Anfang“) = gespeicherte Kettenrichtung","Verhältnis 0,25 von beiden Enden z = 5/15 ✔; Länge 5 = Verhältnis 0,25 ✔; Kante 20 → 40, Punkt folgt ✔; Punkt auf Kreiskante exakt auf r = 6 ✔; Schnitt Achse/Ebene (−0,5; −1; 0) ✔; parallel → Fehler ✔")
r("D-12",A,"Bezugspunkt","Versatz-KS kartesisch/zylindrisch/sphärisch, Punkttabelle, Datei",B,"Basis","Creo 11 Hilfe *To Create Datum Points Offset from a Coordinate System* (r12-URL nicht verifiziert)","**neu** `PointKind::Offset` mit `csys` und `CoordType::{Cartesian, Cylindrical, Sphärisch}`; Dialog `featuretab.rs`","T","je Feature ein Punkt (keine Punkttabelle), kein Import aus Datei","zylindrisch (2; 90°; 5) → (0; 2; 5) ✔; sphärisch (3; 0°; 90°) → (3; 0; 0), (3; 45°; 0°) → (0; 0; 3) ✔")
r("D-13",A,"Bezugskurve","Durch Punkte",B,"Basis","Creo 12 Hilfe *Datum Curve* (URL nicht verifiziert)","`CurveDef {points, spline}`","P","keine Endbedingungen (Tangente/Krümmung)","—")
r("D-14",A,"Bezugskurve","Aus Gleichung, aus Datei, auf Fläche",B,"Basis","s. D-13","nicht vorhanden","F","—","Kurve x=r·cos(t)… gegen analytische Länge prüfen")
r("D-15",A,"Koordinatensystem","Versatz/Drehung zu BASIS",B,"Basis","—","`CsysDef` (x,y,z,rx,ry,rz relativ zu BASIS)","T","keine referenzierte Lage (Ursprung auf Punkt, Achsen an Kanten)","—")
r("D-16",A,"Referenzersetzung","Referenzen eines Features neu wählen",B,"Basis","—","Neudefinieren im Dashboard (`featuretab.rs`); **neu** Werkzeug „Referenzen ersetzen…“ (Modellbaum-Kontextmenü, `minibar.rs` `replace_refs_dialog`): alte Referenz aus der Liste (`features::list_refs`), neue im Grafikfenster wählen, in einem oder allen KEs; `ModelData::replace_references` prüft Typ (Ebene↔Ebene/ebene Fläche, Achse↔Achse, Punkt↔Punkt, Fläche↔Fläche, Kante↔Kante) und Reihenfolge (kein Bezug nach vorn), Regenerierung muss gelingen; MCP `list_references`, `replace_references`; Tests `tests/replace_references.rs` (6)","T","Bezugspunkt-Listen (`points: Vec<u64>`) und Skizzenreferenzen werden nicht ersetzt; keine Hervorhebung der alten Referenz im Grafikfenster; „Ersetzen durch Kopie/Pfad“-Varianten aus Creo fehlen","FRONT → DTM (z 30): Quader z 30…40 ✔, zurück z 0…10 ✔; Bezugsebene → Deckfläche (z 10…15) → DTM (z 30…35) ✔; in allen KEs: Datum + 2 Quader ✔; späteres KE, Ebene→Achse, unbenutzt, gleich, kein Bezugselement → Fehler, Modell unverändert ✔; Rundung auf Gegenkante: gleiches Volumen ✔; MCP mit Rückgängig ✔")
# ---------------- 3 Skizzierer
A="3 Skizzierer"
r("S-01",A,"Geometrie","Linie, Kreis, Bogen, Punkt, Spline, Ellipse, Kegelschnitt, Text, KS, Ecke",B,"Basis","Creo 12 Hilfe *Sketcher* (URL nicht verifiziert)","`SkKind` (`sketch/sketch.rs`), `app/sketcher.rs` (4379 Z.); Tests `tests/sketch_tools_creo.rs`","P","Erzeugungsvarianten je Werkzeug nicht einzeln geprüft","—")
r("S-02",A,"Bedingungen","Koinzident, H, V, parallel, senkrecht, gleich, tangential, Punkt auf, Mitte, symmetrisch, fix",B,"Basis","s. S-01","`SkCType`","P","—","—")
r("S-03",A,"Bedingungen","Gleiche Krümmung (G2) / Spline-Endbedingungen",B,"Basis","s. S-01","kein `SkCType` dafür; Suche „curv“ in `sketch/`","F","—","Spline an Bogen mit gleicher Krümmung; Krümmungsdifferenz < 1e-6")
r("S-04",A,"Bemaßung","Abstand, H/V-Abstand, Radius, Durchmesser, Winkel, rho, Umfang, Ordinaten",B,"Basis","s. S-01","`SkCType` Distance…Ordinate","P","—","—")
r("S-05",A,"Bemaßung","Bogenlänge, Spline-Tangentenwinkel, Krümmungsmaß",B,"Basis","s. S-01","`arc_length` nur in 2D-Konstruktion (`draft/de.rs`), nicht im 3D-Skizzierer-Solver","F","—","—")
r("S-06",A,"Maßstatus","schwach / stark / gesperrt / Referenz",B,"Basis","s. S-01","`SkConstraint::weak`, `locked`, `reference`","P","—","—")
r("S-07",A,"Text","Text entlang Kurve, parameterabhängig",B,"Basis","s. S-01","`SkText` (Font, Verhältnis, Neigung); kein Kurvenbezug, kein &param","F","—","—")
r("S-08",A,"Krümmungsdarstellung","Krümmungskamm für Splines",B,"Basis","s. S-01","nicht gefunden (`curvature_comb`, „Krümmung“)","F","—","—")
# ---------------- 4 Parameter/Beziehungen
A="4 Parameter & Beziehungen"
r("P-01",A,"Parametertypen","Real, Integer, String, Ja/Nein",B,"Basis",L("fundamentals/fundamentals/About_Parameter_Properties.html"),"**neu** `Parameter::kind: ParamType {Real, Integer, String, YesNo}` (`features.rs`); `ModelData::evaluate_all` → `Evaluated {vars, strings, errors}`; `RegenResult::strings`; Typ-Spalte im Parameterdialog (`app/toolsdlg.rs`); MCP `set_parameters types`; Tests `tests/parameter_types.rs` (6)","OK","Zeichenkettenparameter erscheinen noch nicht automatisch in Zeichnungsnotizen (&NAME)","Ganzzahl 2,5 → Fehler ✔; JA/NEIN → 1/0 ✔; Text ohne Anführungszeichen ✔; alter Real-Parameter mit \"…\" wird als Text gelesen ✔; alte Dateien ohne Typ laden als Real ✔")
r("P-02",A,"Einheiten","Einheiten an Real-Parametern, Dimensionsprüfung",B,"Basis",L("fundamentals/fundamentals/About_Parameter_Properties.html"),"**neu** `Parameter::unit` (Einheitentext aus `eng::units`); Wert in seiner Einheit, verwendet in mmNs-Modelleinheiten mit Grad (`units::to_model`); `expr::dimension` prüft + − Vergleiche, Zuweisungen, Formeln, IF-Bedingungen, sin/cos (Winkel), sqrt, ^n; Spalte „Einheit“ in der Parametertabelle; MCP `set_parameters units`; Tests `tests/parameter_units.rs` (5)","T","keine Einheitenprüfung von Bemaßungsfeldern (Länge vs. Winkel an KE-Maßen); Modelleinheitensystem fest mmNs (kein Wechsel auf inch lbm s); reine Zahlen passen sich in Summen an; Parametertabelle zeigt den Wert so, wie er eingegeben wurde","2 in → 50,8 mm Tiefe ✔; Formel aus Parametern mit Einheit nicht doppelt umgerechnet (L·2 = 101,6) ✔; 0,5 rad = 90/π ° ✔; Länge = Winkel, Länge + Winkel, sin(Länge), IF L > ANG → Fehler ✔; unbekannte Einheit, Einheit an Ganzzahl → Fehler ✔")
r("P-06",A,"Parametrische Notizen","&NAME in Zeichnungsnotizen",B,"Basis",L("fundamentals/fundamentals/About_Parameter_Properties.html"),"**neu** `drawing::expand_note` + `NoteValues`: Parameter (Zahl in ihrer eigenen Einheit, Text wie eingegeben) und Systemnamen &model_name, &dwg_name, &scale, &current_sheet, &total_sheets, &todays_date, &material; `\\&` hält ein &; unbekannte Namen bleiben stehen; Zeichnung `sheet_scene`; Test `tests/parameter_units.rs`","T","Notizen zeigen Werte, sind aber nicht editierbar verknüpft (kein Ändern des Parameters aus der Notiz); Zahlformat = Nachkommastellen der Zeichnung; Systemnamen-Liste unvollständig (z. B. &type, &format fehlen)","&L (2 in) → „2“, &d → „12.5“, &Werk → „Stahl“, &MODEL_NAME, &scale, \\&B, &UNBEKANNT ✔")
r("P-03",A,"Eingeschränkte Parameter","Wertelisten/Bereiche",B,"Basis",L("fundamentals/fundamentals/Properties_of_the_Restricted_Value_Parameters.html"),"`ModelData::restricted` (Namensliste)","?","Semantik der Einschränkung nicht verifiziert","—")
r("P-04",A,"Beziehungen","Zuweisungen in Reihenfolge, Funktionen",B,"Basis",L("fundamentals/fundamentals/About_Relations_1.html"),"`ModelData::evaluate_parameters`, `model/expr.rs` (+ **neu** sinh/cosh/tanh, mod, floor/ceil/round mit Nachkommastellen); Test `tests/relations_logic.rs`","OK","Beziehungen können nur Parameter setzen, keine Maße per Symbol (d12)","Funktionswerte exakt ✔")
r("P-05",A,"Beziehungen","IF/ELSE, Vergleiche, Stringfunktionen (rtos, itos …)",B,"Basis",L("fundamentals/fundamentals/Operators_and_Functions_for_Strings.html"),"Vergleiche == != <> ~= < <= > >=, & | ! ~, IF … ELSE … ENDIF geschachtelt; **neu** typisierte Werte `expr::Val {Num, Str}`, Textliterale, Verkettung mit +, Textvergleiche, ITOS, RTOS, STRING_LENGTH, SEARCH, EXTRACT, UPPER, LOWER, YES/NO/TRUE/FALSE (`model/expr.rs`); Tests `tests/relations_logic.rs` (4), `tests/parameter_types.rs`","OK","kein ELSE IF in einer Zeile","TEXT = MAT + \" \" + rtos(T) + \" mm\" → „Stahl 1.5 mm“ ✔; SEARCH 1-basiert, 0 wenn fehlt ✔; Text + Zahl → Fehler mit Hinweis auf itos ✔")
r("P-06",A,"Pro/PROGRAM","bedingte Feature-/Komponentenexistenz, Eingaben",B,"Basis",L("fundamentals/program/about_input_parameters_and_prompts.html"),"nicht vorhanden (Familientabelle kann Features ein/aus)","F","—","—")
r("P-07",A,"Zyklen","Erkennung zyklischer Abhängigkeiten",B,"Basis","—","**neu** Abhängigkeitsreihenfolge über `expr::identifiers`, Zykluserkennung in `ModelData::evaluate_all` (Meldung „A → B → A“, abhängige Parameter gemeldet, unabhängige weiter ausgewertet); MCP lehnt Zyklen ab und rollt zurück","OK","Zyklen über Beziehungen (sequenziell, wie in Creo) werden nicht gesucht","A = B·2, B = C+1, C = 4 in beliebiger Reihenfolge → 10/5 ✔; A ↔ B → Fehler, D = A·2 gemeldet, E = 7 bleibt ✔; X = X+1 ✔")
# ---------------- 5 Extrusion/Drehung/Rippe
A="5 Extrusion, Drehung, Rippe"
r("E-01",A,"Profil","Volumen/Fläche/dünn, hinzufügen/entfernen",B,"Basis",L(PM+"About_the_Extrude_User_Interface.html"),"`ExtrudeDef` (surface, thin, remove, capped); Tests `tests/surface_features.rs`, `tests/extrude_zero_depth.rs`","OK","—","—")
r("E-02",A,"Profil","Tiefe: Variabel, Symmetrisch, Bis nächste, Durch alle, Bis ausgewählte",B,"Basis",L(PM+"About_the_Depth_Options.html"),"`DepthType`; `Regen::apply` Extrude-Zweig; **neu** Endreferenz auch Bezugspunkt (`to_point`); MCP `depth_type=to_selected, to=…` (**neu**); Test `tests/depth_options.rs::side_one_up_to_a_datum_point`","OK","„Bis ausgewählte“ nur Ebene/ebene Fläche/Punkt, nicht Kurve oder gekrümmte Fläche","bis Punkt z = 42 → Volumen 100·12 ✔; Punkt verschoben → folgt ✔; Punkt hinter Skizzierebene → Fehler ✔")
r("E-03",A,"Profil","Tiefe „Durch bis“ (Through Until)",B,"Basis",L(PM+"About_the_Depth_Options.html"),"**neu** `DepthType::ThroughUntil`, `ExtrudeDef::until_face` (eben oder zylindrisch); Auswahlziel `PickTarget::UntilFace`; MCP `depth_type through_until`, `until`; Tests `tests/depth_options.rs` (3)","T","nur ebene und zylindrische Zielflächen (keine Freiform/Kegel); Zylinder von außen: Schnitt mit Zylinder + „Schatten“-Halbraum, gilt für Zylinderachse quer zur Profilrichtung","Pfosten bis Zylinder r 20 endet auf der Mantelfläche (√391 … 20) ✔, folgt r 20 → 25 ✔; bis ebene Deckfläche → Volumen exakt ✔; ohne Fläche → Fehler ✔")
r("E-04",A,"Profil","Seite 2 unabhängig (alle Tiefenoptionen)",B,"Basis",L(PM+"About_the_Extrude_User_Interface.html"),"`Side2` + **neu** `ToNext`, `ToSelected` (`to_ref2`/`to_point2`); `Regen::to_next`; Dialog „Seite 2“; MCP `side2`, `depth2`, `to2`; Tests `tests/depth_options.rs` (2)","T","Seite 2 „Durch bis“ fehlt","Seite 2 bis Plattenoberseite → Volumen exakt, folgt Plattendicke ✔; bis VORNE und bis Punkt z = 12 ✔; Endreferenzen als Eltern-KE ✔")
r("E-05",A,"Profil","Schräge, Verdrehung",B,"Basis","—","`taper`, `twist` (SolidWork-Erweiterung, Creo hat keine Verdrehung im Extrude)","P","—","—")
r("E-06",A,"Drehen","Winkel, symmetrisch, Fläche",B,"Basis","Creo 12 Hilfe *Revolve* (URL nicht verifiziert)","`RevolveDef {symmetric, angle, surface}` + **neu** `angle2` (Seite 2); Dialog „Optionen“; MCP `angle2`; Test `tests/depth_options.rs::revolve_with_a_second_side`","T","kein „bis ausgewählt“ für Drehwinkel","90° + 45° = Volumen von 135° ✔; beidseits der Skizzierebene ✔; > 360° → Fehler ✔")
r("E-07",A,"Drehen","Achse außerhalb der Skizze (Achse oder Kante), Bis ausgewählt, Dünn (mittig/einseitig), offener Halbschnitt",B,"Basis","Creo 12 Hilfe *Revolve* (URL nicht verifiziert)","**neu** `RevolveDef::axis` (Bezugs-/Feature-/Weltachse) bzw. `axis_edge` (gerade oder kreisförmige Kante), muss in der Skizzierebene liegen, Vorrang vor der Mittellinie; `to_ref`/`to_point` und `to_ref2`/`to_point2` (Bis ausgewählt: Ebene durch die Achse oder Bezugspunkt, erster Treffer in Drehrichtung); `thin_side` (mittig, Seite 1, Seite 2; Polylinien als eine Wand mit Gehrung `thin_chain_regions`); `thin`/`thickness` (Kurven mittig aufgedickt, an der Achse abgeschnitten: `clip_regions_to_side`), offener Halbschnitt mit beiden Enden auf der Achse wird entlang der Achse geschlossen (`Sketch::closed_on_axis`); Toleranz relativ zur Skizzengröße; Sketcher zeigt Halbschnitt/externe Achse als erfüllt; Registerkarte: Achswahl (Auswahl im Modell oder Liste), „Dünn“; Optionen; MCP `add_revolve axis/axis_edge/to/to2/thin/thickness/thin_side`; Tests `tests/revolve_smooth.rs` (21)","T","dünne Querschnitte ohne exakte Flächen (facettiert); Einseitig-Dünn nur für eine zusammenhängende Kette; Bis ausgewählt nicht für Flächen, die die Achse nicht enthalten","Hohlzylinder, Zylinder, Kegel, Viertel, Torus (auch an der Achse), Kugel aus Halbkreis: Pappus/Formel exakt (B-rep 1e-6, Netz über 64-Eck-Faktor) ✔; dünne Wand von der Achse exakt nach Beschnitt ✔; Einstich um Weltachse ✔; Kante als Achse ✔; bis RECHTS 90° beide Richtungen, bis Punkt 135°/225°, Seite 2 bis Punkt ✔; Dünn Seite 1/2/mittig, L-Wand mit Gehrung (Pappus) ✔")
r("E-07",A,"Rippe","Profil- und Leitkurvenrippe",B,"Basis","—","`RibDef::trajectory`","P","—","—")
# ---------------- 6 Zug/Verbund/Helix
A="6 Zug, Verbund, Helix"
r("Z-01",A,"Zug","konstanter Querschnitt, Volumenzug, Zug-Verbund",B,"Basis","Creo 12 Hilfe *Sweep* (URL nicht verifiziert)","`SweepDef`, `SweepMode {Normal, Blend, Volume}`","P","eine Leitkurve","—")
r("Z-02",A,"Zug","variabler Querschnitt mit trajpar, mehrere Leitkurven",B,"Basis","s. Z-01","**neu** `SweepDef::trajectories` (zusätzliche Leitkurven in der Leitkurvenebene); Querschnitt wird je Station neu gelöst (`Regen::variable_sweep`, ≥ 48 Stationen + Ecken) mit `TRAJPAR` und `TRAJn_X/TRAJn_Y` (Durchstoßpunkt der Leitkurve n in Querschnittskoordinaten); `builders::loft_varying`; Dialog „Referenzen“ ▸ Zusätzliche Leitkurven, Skizzenplatz `Slot::Rail`, Modellbaum-Einträge; MCP über `add_feature_json`; Tests `tests/variable_sweep.rs` (6)","T","nur normaler Zug (nicht Volumenzug/Zug-Verbund); Zusatzleitkurven nur in der Ebene der Hauptleitkurve; keine Orientierungsoptionen (Z-03); Querschnitt darf Kontur-/Punktzahl nicht ändern; zwischen Stationen linear","Höhe 5+5·trajpar → V = 7500 exakt ✔; Höhe = Abstand zur Zusatzleitkurve → V = 15000 exakt ✔; konstanter Querschnitt auf Bogen = normaler Zug ✔; zu kurze Leitkurve, trajpar im Volumenzug → Fehler ✔; Speichern/MCP ✔")
r("Z-03",A,"Zug","Orientierung (Normal zu Leitkurve/Projektion/konstante Normale)",B,"Basis","s. Z-01","**neu** `SweepDef::orient: SweepOrient {NormalToTrajectory, NormalToProjection, ConstantNormal}` + `orient_dir: AxisRef` **oder** `orient_plane` (Normale einer Bezugsebene/Fläche); **X-Leitkurve** `x_traj` (Querschnitts-x zeigt zum Durchstoßpunkt einer Zusatzleitkurve); `regen::sweep_orient_axes` (Schnittachsen je Segment), `builders::sweep_rings_framed` (Gehrung an der Winkelhalbierenden der Schnittebenen, bei konstanter Normale reine Verschiebung); Skizzierebene des Querschnitts und Flächenenden folgen der Steuerung; auch mit variablem Querschnitt; Dialog „Referenzen“ ▸ Schnittebenensteuerung mit Richtung (Weltachsen, Bezugsachsen); MCP über `add_feature_json`; Tests `tests/sweep_orientation.rs` (7) + 1 in `tests/variable_sweep.rs`","T","nur normaler Zug; Richtung nicht als Kante; horizontale/vertikale Steuerung „Normal zu Fläche“ fehlt (Automatisch und X-Leitkurve vorhanden); Leitkurven sind eben, daher wirkt „Normal zu Projektion“ nur mit einer Richtung in oder schräg zur Leitkurvenebene anders als normal zur Leitkurve","konstante Normale X → V = A·Δx exakt, x-Ausdehnung 100 ✔; Projektion entlang Y → V = A·100, Lage y −2…52, z-Breite 10 ✔; Projektion entlang Z = Gehrungszug A·(50+50√2) ✔; senkrechtes/paralleles Segment, fehlende Richtung, Volumenzug → Fehler ✔; Speichern/MCP ✔; Ebene RECHTS als Normale = X-Achse ✔; X-Leitkurve bei y = ±10 dreht den Querschnitt (y 0…10 bzw. −10…0, z ±1) und die Skizzierebene ✔; Leitkurve durch die Hauptleitkurve → Fehler ✔")
r("Z-04",A,"Helix","konstante Steigung, links/rechts, entfernen",B,"Basis",L(PM+"To_Set_the_Pitch_in_Helical_Sweeps_and_Volume_Helical_Sweeps.html"),"`HelixDef {pitch, left_handed, remove}`; Federtest Pappus (`tests/engineering.rs`)","OK","—","—")
r("Z-05",A,"Helix","variable Steigung über Steigungspunkte",B,"Basis",L(PM+"To_Set_the_Pitch_in_Helical_Sweeps_and_Volume_Helical_Sweeps.html"),"**neu** `HelixDef::pitch_points: Vec<PitchPoint {at, pitch}>`, `features::helix_angle` (exakt integriert, linear zwischen Punkten); Dialog „Variable Steigung“; MCP über `add_feature_json`; Tests `tests/new_features.rs` (2)","OK","Steigung nur linear zwischen Punkten (Creo bietet auch geglättete Verläufe); Querschnittprüfung gegen kleinste Steigung","Steigung 10→20 über 50: Windungen 5·ln 2 exakt ✔, Volumen nach Pappus (1 %) ✔; Punkt außerhalb / doppelt → Fehler ✔")
r("Z-06",A,"Helix","Volumenhelix",B,"Basis",L(PM+"About_the_3D_Helical_Sweep_User_Interface.html"),"**neu** `HelixDef::volume`: Querschnitt mit eigener Mittellinie → rotationssymmetrisches Werkzeug (32 Schritte), das entlang der Spirale geführt wird und sich mit ihr um die Spiralachse dreht; überstrichener Bereich = Vereinigung der konvexen Hüllen aufeinanderfolgender Lagen (`builders::convex_sweep`, ≥ 36 Lagen je Windung, Sehnenfehler ≤ 1 % der Werkzeuggröße); auch mit variabler Steigung; Dialog Typ „Volumen-Spiralzug“; MCP über `add_feature_json`; Tests `tests/volume_helix.rs` (5)","T","nur konvexe Werkzeuge (Scheibe, Kugel, Kegel mit Kontur an der Achse); Werkzeugachse liegt in der Meridianebene, keine Neigungs-/Orientierungsoptionen; Hüllennäherung zwischen Lagen; Rechenzeit ~1 s je 2 Windungen (Debug)","Kugelwerkzeug: Volumen zwischen beweisbaren Schranken (Inkugel des Polyeders × Sehnenlänge … Rohr r+Pfeilhöhe), 0,971 × exaktes Rohr bei Inkugelfaktor 0,958 ✔; Nut in Welle ✔; fehlende Mittellinie, Ringwerkzeug (nicht konvex), Querschnitt beidseits der Achse → Fehler ✔; Speichern/MCP ✔")
# ---------------- 7 Rundung/Fase
A="7 Rundung, Fase"
r("R-01",A,"Rundung","Sätze, Querschnitte Kreis/Konisch/C2/D1×D2",B,"Basis",L(PM+"About_the_Round_User_Interface.html"),"`RoundDef::sets`, `RoundSection`; Tests `tests/creo_dashboards.rs`, `tests/round_corner.rs`","P","Ausführungspfad je Querschnitt nicht einzeln verifiziert","—")
r("R-02",A,"Rundung","variabler Radius",B,"Basis","s. R-01","`RoundSet::variable` (nur Anfang/Ende)","T","keine Zwischenradien an Kantenpositionen","Radius 2/5/2 an 0/0,5/1")
r("R-03",A,"Rundung","Vollrundung, durch Kurve, Sehne, Flächen verlängern, Abrollkugel/Normal Leitkurve",B,"Basis","s. R-01","`full`, `curve`, `chord`, `extend_surfaces`, `method`","P","—","—")
r("R-04",A,"Rundung","Übergänge: Stop at Reference, Intersect, Patch, Blend, Continue, Round Only",B,"Basis",L(PM+"Round_Transition_Types.html"),"`TransitionKind {Standard, Sphere, CornerChamfer}`","T","nur Kugelecke/Eckfase","Stop at Reference an Ebene; Rundung endet dort")
r("R-05",A,"Rundung","Stück ausschließen",B,"Basis","s. R-01","`RoundSet::excluded`","P","—","—")
r("R-06",A,"Rundung","Gehrung an Ecken zweier gerundeter Kanten (Ecke mit zwei Rundungen)",B,"Basis",L(PM+"Round_Transition_Types.html"),"**neu** Option „Feine Rundungen“ `RoundDef::fine`: wo sich genau zwei Ketten eines Satzes in einer Ecke treffen, wird jedes Werkzeug über die Ecke verlängert und an der Winkelhalbierenden-Ebene geschnitten (`builders::clip_halfspace`), die Werkzeuge gehen einzeln lokal ab (vorher vereint: an der Schneeflocke >15 min, jetzt ~7 s), auch mit „Flächen verlängern“; Rundungsbogen 48 statt 15 Facetten (`round_section_n`); Dashboard-Gruppe „Qualität“, Optionen, MCP `add_round fine`; Tests `tests/fine_rounds.rs` (6)","T","nicht Creos Standardverhalten (dort Übergangstypen); Gehrung exakt nur, wenn beide Kanten eine gemeinsame Fläche und gleichen Radius haben; Ecken mit drei Rundungen weiter über Eckblends; exakter B-rep-Pfad bei Gehrung abgeschaltet; nur Kreisquerschnitt bekommt die feinere Teilung","Sechskantloch R2: entferntes Volumen = Profilfläche × Schwerpunktbahn (79,96678 mm³, Abweichung 1e-9) ✔; ohne Option bleiben Keile (78,16 statt 80,46) ✔; Speichern/MCP ✔; mit Flächen verlängern dasselbe exakte Volumen, geschlossener Körper ✔")
r("R-06",A,"Automatische Rundung","Auto Round (konvex/konkav)",B,"Basis","Creo 12 Hilfe *Auto Round* (URL nicht verifiziert)","nicht gefunden","F","—","—")
r("R-07",A,"Fase","D×D, D1×D2, Winkel×D, 45×D, O×O, O1×O2, Eckfase",B,"Basis",L(PM+"About_Chamfer_Transitions.html","Chamfer-Themen"),"`ChamferKind`, `ChamferDef::corner`; Tests `tests/chamfer_app.rs`","P","—","—")
# ---------------- 8 Schale/Versatz/Schräge
A="8 Schale, Versatz, Schräge"
r("H-01",A,"Schale","geschlossen / entfernte Flächen / Standarddicke",B,"Basis",L(PM+"About_the_Shell_Feature.html"),"`ShellDef {faces, thickness}`; `Regen::apply` Shell (Ebenenversatz, Rückfall `builders::shell_walls` bei Topologieänderung an Ecken, G-007); Tests `tests/shell_options.rs`, `tests/shell_walls.rs`","OK","Rückfallverfahren überspringt ungültige Hüllstücke (nicht beobachtet, aber nicht ausgeschlossen)","offener Kasten 40×30×20, Wand 2 → Volumen 24000 − 36·26·18 ✔")
r("H-02",A,"Schale","individuelle Flächendicken",B,"Basis",L(PM+"About_the_Shell_Feature.html"),"**neu** `ShellDef::other: Vec<ShellFaceThickness>`; Auswahlziel `PickTarget::ShellOther`; Dialog „Nicht-Standard-Dicke“; MCP `other_thickness`; Tests `tests/shell_options.rs` (3)","OK","—","+X-Wand 5 mm → Volumen 24000 − 33·26·18 ✔; tiefer → bleibt ✔; Zylinderwand 3 mm bei Boden 1 mm ✔; entfernte Fläche mit Dicke / Dicke 0 → Fehler ✔")
r("H-03",A,"Schale","ausgeschlossene Flächen (Teilschale)",B,"Basis",L(PM+"To_Create_a_Shell_Feature_by_Excluding_Surfs.html"),"**neu** `ShellDef::excluded`; KEs der gewählten Flächen bleiben massiv, Höhlung hält Wanddicke Abstand (`Regen::apply` Shell); Auswahlziel `PickTarget::ShellExclude`; MCP `add_shell exclude`; Tests `tests/shell_options.rs` (3)","T","Ausschluss wirkt je materialhinzufügendem KE, nicht je Einzelfläche; Optionen konvexe/konkave Ecke fehlen; nicht mit „Nach außen“","Zapfen 10×10×10 an Quader: ohne Ausschluss hohl, mit Ausschluss Volumen offener Kasten + 1000 ✔, folgt Länge 15 ✔; Basis ausgeschlossen am reinen Quader → Fehler ✔")
r("H-04",A,"Schale","Dickenrichtung (nach außen)",B,"Basis","s. H-01","**neu** `ShellDef::outward`; Dialog „Nach außen“; MCP `outward`; Test `tests/shell_options.rs::thickness_outward_keeps_the_original_as_the_inside`","OK","—","Außenmaß −22…22 × −17…17 × −2…20, Volumen 44·34·22 − 24000 ✔")
r("H-05",A,"Zugschräge","Scharnierebene, konstanter/variabler Winkel",B,"Basis",L(PM+"About_the_Draft_Feature.html"),"`DraftDef {hinge, angle, angle2}`","T","nur Anfang/Ende-Winkel","—")
r("H-06",A,"Zugschräge","getrennte Entformungsrichtung, geteilte Schräge, zwei Scharniere",B,"Basis",L(PM+"To_Create_a_Variable_Draft.html"),"nicht in `DraftDef`","F","—","—")
r("H-07",A,"Zugschräge","variable Entformungsrichtung",B,"Basis",L(PM+"About_the_Variable_Pull_Direction_Draft_Feature.html"),"nicht vorhanden","F","—","—")
r("H-08",A,"Versatz","Flächenversatz (Standard/Schräge/Erweitern/Ersetzen)",B,"Basis","Creo 12 Hilfe *Offset* (URL nicht verifiziert)","`SurfOp` (Offset/Extend …, s. `features.rs`)","?","Unterarten nicht geprüft","—")
# ---------------- 9 Bohrung/Gewinde
A="9 Bohrung, Gewinde"
r("B-01",A,"Bohrung","einfach, Senkung, Stirnsenkung, Standard, skizziert, geometrielos",B,"Basis",L(PM+"Hole_Placement_References.html","Hole-Themen"),"`HoleDef` (ty, sketched, lightweight)","P","—","—")
r("B-02",A,"Bohrung","Platzierung linear/radial/Durchmesser/koaxial/auf Punkt",B,"Basis",L(PM+"Hole_Placement_References.html"),"`HolePlacement`","P","—","—")
r("B-03",A,"Bohrung","Gewindetiefe ≠ Bohrtiefe, Notiz",B,"Basis","s. B-01","`thread_depth`, `note`","P","—","—")
r("B-04",A,"Gewinde","Normreihen ISO grob/fein, UNC, UNF, Rohrgewinde",B,"Basis","s. B-01","`ThreadStd {Iso, Unc}`; Tabellen ISO 261/273, ASME B1.1 (`model/threads.rs`)","T","kein UNF/Rohrgewinde in Bohrung","—")
r("B-05",A,"Bohrung","eigene Bohrungstabellen",B,"Basis","s. B-01","nicht vorhanden","F","—","—")
r("B-06",A,"Kosmetisches Gewinde","auf Zylinderfläche, Zeichnungsdarstellung",B,"Basis","s. B-01","`ThreadDef` (Fläche, d, P, Länge); Zeichnung: nicht geprüft","T","Zeichnungsdarstellung ungeprüft","—")
# ---------------- 10 Muster
A="10 Muster, Spiegeln, Kopien"
r("M-01",A,"Muster","Richtung (1/2), Achse, Füllen, Kurve, Tabelle (xyz)",B,"Basis",L(PM+"About_the_Pattern_Feature.html"),"`PatternKind`, `PatternDef`; Tests `tests/sketch_and_patterns.rs`","P","—","—")
r("M-02",A,"Muster","Bemaßungsmuster (Maßinkremente)",B,"Basis",L(PM+"About_Dimension_Patterns.html"),"**neu** `PatternKind::Dimension`, `PatternDef::dim_incs: Vec<DimIncrement {path, inc}>`, `features::bump_field`; jede Instanz wird mit geänderten Maßen regeneriert; Dialog „Bemaßung ▸ Maße“; MCP `add_pattern kind=dimension, increments`; Tests `tests/dimension_pattern.rs` (4)","OK","nur eine Richtung; Maße über Feldpfad statt Klick auf Maß im Grafikfenster","Taschen 2/3/4/5 tief, je 20 mm versetzt → Volumen exakt ✔; folgt Ausgangstiefe ✔; Inkrement aus Parameter ✔; Bohrung Ø 4 + 2 je Instanz → vierte Ø 10 bei x 20 ✔")
r("M-03",A,"Muster","Referenz-, Punktmuster",B,"Basis",L(PM+"About_Point_Patterns.html"),"**neu** `PatternKind::Point` (skizzierte Punkte auf `sketch_plane`, Bezugspunkte `point_ids`, ein Punkt am Ausgangs-KE trägt dieses selbst) und `PatternKind::Reference` (`ref_pattern` oder automatisch das Muster eines Eltern-KEs; `RegenResult::pattern_xforms`); Werkzeug-KEs als Kopien, KEs ohne Werkzeugkörper je Instanz neu (geprüft am kosmetischen Gewinde; Schräge ungeprüft) auf verschobenen Referenzen (`features::moved_refs`, Eigentümer → gefolgtes Muster); jede verschobene Referenz muss auf dem Teil liegen (`Regen::missing_moved_ref`); Dialog „Punkt“/„Referenz“, Auswahlziel `PickTarget::PatternPoints`; MCP `add_pattern kind=point|reference`; Tests `tests/point_reference_patterns.rs` (6)","OK","Punktmuster aus Koordinatensystemen/Punktdateien fehlt; Bezugspunkt des Ausgangs-KEs = Mitte seines Werkzeugkörpers in der Musterebene; gekrümmte Referenzen werden mit 35 % der Flächengröße als vorhanden erkannt (Instanzen sind während der Regeneration anders facettiert)","Bohrungen an 2 Skizzen- + 1 Bezugspunkt → Volumen exakt, Lage ±0,05 ✔; Fase folgt Bohrungsmuster automatisch, 3 × Fasenvolumen ✔, folgt 3 → 4 Instanzen und Auslassen ✔; Instanz neben dem Teil → Fehler statt fremder Kante ✔; kosm. Gewinde an jeder Bohrung, folgt Ø 6 → 8 ✔; Senkung ohne Eltern-KE verlangt Musterwahl ✔; Bemaßungsmuster nicht folgbar ✔")
r("M-04",A,"Muster","Instanzen ausschließen",B,"Basis",L(PM+"About_the_Pattern_Feature.html"),"**neu** `PatternDef::excluded` ([i, j], 1-basiert); `RegenResult::pattern_instances`; Dialog „Optionen ▸ Instanzen“; MCP `add_pattern exclude`; Tests `tests/pattern_exclude.rs` (5)","OK","Auswahl der Instanz im Grafikfenster (schwarzer Punkt) fehlt, nur Liste","4×3-Gitter ohne [2,1], [4,3] → 10 Instanzen, Lücken an den richtigen Stellen ✔; Anzahl ändern behält Ausschlüsse ✔; Achsen- und Tabellenmuster ✔; Ausgangs-KE → Fehler ✔")
r("M-05",A,"Muster","Füllgitter Quadrat/Raute/Dreieck/Kreis/Spirale",B,"Basis",L(PM+"To_Create_a_Fill_Pattern.html"),"`FillGrid` + **neu** `Circle`, `Spiral`, `FillGrid::points` (Spirale mit exakter Bogenlänge); MCP `add_pattern kind=fill, grid`; Tests `tests/fill_grids.rs` (3)","OK","—","Kreis: Ringe 6/13/19 bei r 10/20/30 ✔; Spirale: Punkte auf r = s·θ/2π, Abstand ≤ s ✔; 39 Bohrungen im Kreis r 35 → Volumen exakt ✔")
r("M-06",A,"Spiegeln","Features an Ebene",B,"Basis","—","`MirrorDef`","P","kein Spiegeln ganzer Körper/Geometrie geprüft","—")
# ---------------- 11-12 Flächen / Style
A="11 Flächenmodellierung"
r("F-01",A,"Flächenoperationen","Füllen, Verbund, Trimmen, Verlängern, Zusammenführen, Projizieren, Schneiden, Aufdicken, Solidifizieren",B,"Basis",L("surfacing/surface/About_Advanced_Surface_Features.html"),"`SurfOp` (s. `features.rs` Z. 901 ff.), UI `featuretab.rs`","?","jede Unteroperation einzeln zu prüfen (nächster Auditabschnitt)","—")
r("F-02",A,"Berandungsverbund","Kurven in zwei Richtungen, Randbedingungen frei/tangential/Krümmung/normal, Streckfaktor",B,"Basis",L("surfacing/surface/About_Defining_Boundary_Conditions.html"),"nicht gefunden (kein `SurfOp` mit Randbedingungen)","F","geprüft: `SurfOp`, `model/surfaces.rs` (Kopf), Suche „boundary“","—")
A="12 Style, Freestyle, Warp"
r("Y-01",A,"Style","Kurven, G1/G2/G3-Anschlüsse",B,"Basis",L("surfacing/style/About_Curve_Connections.html"),"`SurfOp` Style mit Höhenfeld 16 Werte (`heights`, `size`, `level`)","T","Höhenfeld-Patch, keine Style-Kurven/Anschlüsse","—")
r("Y-02",A,"Freestyle","Kontrollnetz, Knicke, Unterteilung",B,"Basis","Creo 12 Hilfe *Freestyle* (URL nicht verifiziert)","Menüeinträge in `ribbon.rs`/`modelcmds.rs`; Ausführung nicht verfolgt","?","—","—")
r("Y-03",A,"Warp","Warp, Stretch, Bend, Twist, Spine",B,"Basis",L("surfacing/warp/About_the_Warp_Feature.html"),"kein Feature (Treffer nur im Slicer)","F","—","—")
# ---------------- 13 Featureverwaltung
A="13 Featureverwaltung"
r("V-01",A,"Unterdrücken","mit Kindern",B,"Basis","—","`Feature::suppressed`; App unterdrückt Nachfahren (`minibar.rs` `feature_descendants`); Regenerierung meldet jetzt verwaiste Referenzen (`regen.rs`)","T","Kinderermittlung in der App heuristisch (8 % Toleranz); Familientabelle/MCP-Unterdrücken ohne Kinder → jetzt Fehler „Referenz fehlt“ statt stiller Umbindung","—")
r("V-02",A,"Einfügemodus, Umordnen","",B,"Basis","—","`ModelData::insert_index`","P","Umordnen nicht geprüft","—")
r("V-03",A,"UDF","Erzeugen, Platzieren",B,"Basis",L(PM+"To_Create_a_UDF_basic_.html"),"UDF-Dateien (`fileio` schreibt UDFs atomar), UI `toolsdlg.rs`/`creo.rs`","?","variable Maße/abhängige UDFs nicht geprüft","—")
r("V-04",A,"Familientabelle","Parameter- und Featurespalten",B,"Basis",L("fundamentals/fundamentals/About_Family_Tables_1.html"),"`FamilyTable`, `FamilyColumn`","P","verschachtelt/Baugruppenfamilien fehlen","—")
r("V-05",A,"Featuregruppen","",B,"Basis","Creo 12 Hilfe *Groups* (URL nicht verifiziert)","kein Gruppen-Feld in `ModelData`","F","—","—")
# ---------------- 14-15 Baugruppen
A="14 Baugruppen"
r("A-01",A,"Platzierung","Abstand, Winkel, parallel, zusammenfallend, normal, Vorgabe, fix, automatisch",B,"Basis",L("assembly/asm/About_Using_Placement_Constraints.html"),"`AsmCType`; Tests `tests/assembly.rs`","P","—","—")
r("A-02",A,"Platzierung","tangential, zentriert, koplanar, orientiert",B,"Basis",L("assembly/asm/About_Using_Placement_Constraints.html"),"nicht in `AsmCType`","F","—","Kugel tangential an Ebene; Abstand Mittelpunkt = r")
r("A-03",A,"Unterbaugruppen","echte Unterbaugruppen, Komponentenpfade",B,"Basis","—","`model/assembly.rs` `children_of`","?","—","—")
r("A-04",A,"Stückliste","BOM, Ballons",B,"Basis","—","`BomCol` (`model/drawing.rs`)","P","Strukturstückliste ungeprüft","—")
A="15 Top-Down"
r("A-10",A,"Skeleton","",B,"Basis",L("assembly/asm/About_Shrinkwrap_Features.html","Assembly-Themen"),"Treffer nur in Menüs (`ribbon.rs`)","?","—","—")
r("A-11",A,"Shrinkwrap","facettiert",B,"Basis",L("assembly/asm/Types_of_Shrinkwrap_Models.html"),"`modelcmds.rs` erzeugt Import-Feature „Shrinkwrap 1“","T","nur facettierter Körper, keine Flächenteilmenge/zusammengeführter Körper","—")
r("A-12",A,"Copy/Publish Geometry","",B,"Basis",L("assembly/asm/About_Copy_Geometry_Features.html"),"`ModelData::published` (`PublishedGeom`)","?","—","—")
r("A-13",A,"Vereinfachte Darstellungen","",B,"Basis","—","nicht gefunden","F","—","—")
# ---------------- 16 Blech
A="16 Blech"
r("L-01",A,"Wände","Primärwand, Flansch, Saum, Absatz, Biegung, Abwickeln/Zurückbiegen, Stanzen, Prägen, Abwicklung",B,"Basis",L("sheetmetal/sheetmetaldesign/About_the_Flange_Wall_User_Interface.html"),"`SheetOp` (`model/sheet.rs`); Tests `tests/sheetmetal.rs` (Saum, Absatz verifiziert)","OK","—","—")
r("L-02",A,"Freistiche","Biegefreistich Rechteck/rund; getrennt je Seite; Eckfreistiche",B,"Basis",L("sheetmetal/sheetmetaldesign/About_the_Bend_User_Interface.html"),"`ReliefKind`","T","Eckfreistiche, Rip/Stretch/Obround, je Seite fehlen","—")
r("L-03",A,"Biegetabellen","Biegetabelle, Y-Faktor",B,"Basis",L("sheetmetal/sheetmetaldesign/Configuration_Options_for_Sheetmetal.html"),"nur K-Faktor","F","—","—")
r("L-04",A,"Umwandeln","Volumen → Blech, Twist-Wand, gezogene Flansche",B,"Basis",L("sheetmetal/sheetmetaldesign/To_Convert_a_Solid_Part_into_a_Sheet_Metal_Part.html"),"nicht gefunden","F","—","—")
# ---------------- 17-18 Zeichnung
A="17 Zeichnungsansichten"
r("W-01",A,"Ansichten","allgemein, Projektion, Detail, Explosion, Schnitt",B,"Basis",L("detail/views_about_working.html"),"`ViewKind {General, Projection, Detail}`, `DrawView::section`, `exploded`; Tests `tests/drawing.rs`","P","—","—")
r("W-02",A,"Ansichten","Hilfs-, gedrehte, Teil-, Halb-, unterbrochene Ansicht",B,"Basis",L("detail/To_Insert_an_Auxiliary_View.html")+", "+L("detail/To_Insert_a_Broken_View.html"),"nicht in `ViewKind`/`DrawView`","F","—","Hilfsansicht senkrecht zu schräger Fläche; wahre Länge messbar")
A="18 Zeichnungsdetails"
r("W-10",A,"Maße","horizontal, vertikal, ausgerichtet, Radius, Durchmesser",B,"Basis","—","`DimType` (`model/drawing.rs`)","P","—","—")
r("W-11",A,"Maße","Winkel, Ordinaten, Bogenlänge, Koordinaten",B,"Basis","Creo 12 Hilfe *Dimension Types* (URL nicht verifiziert)","nicht in `DimType`","F","—","—")
r("W-12",A,"Form- und Lagetoleranzen","14 Toleranzarten, Materialbedingung",B,"Basis","—","`GChar`, `MatCond`","P","zusammengesetzte Rahmen/Modifikatoren ungeprüft","—")
r("W-13",A,"Tabellen","Wiederholbereiche, Filter, Sortierung",B,"Basis","Creo 12 Hilfe *Repeat Regions* (URL nicht verifiziert)","nur BOM-Tabelle (`BomCol`)","F","—","—")
# ---------------- 19 MBD
A="19 MBD"
r("T-01",A,"Anmerkungen 3D","Annotationen, Gruppen, kombinierte Zustände",B,"Basis",L("model-based_definition/reference_dialog_box.html"),"`Annot3`, `AnnotGroup`, `ComboState` (`features.rs`); `app/annot3d.rs`","P","semantische Referenzen ungeprüft","—")
r("T-02",A,"GD&T Advisor","Validierung, Freiheitsgradbewertung",12,"Erweiterung (GDT_ENTERPRISE)",L("whats_new_pma/gdt_additional_methods_for_semantic.html"),"`app/gdt.rs`, `apps/gdt.rs`","?","Umfang unklar","—")
r("T-03",A,"AP242 PMI","Import/Export",B,"Basis (Interface)","—","`step_import.rs` erwähnt AP242; PMI nicht gelesen (IMPLEMENTATION_PROGRESS „Next steps“)","F","—","—")
# ---------------- 20 Analyse
A="20 Analyse"
r("N-01",A,"Messen","Abstand, Winkel, Radius, Masseneigenschaften",B,"Basis","—","`app/analysis.rs`, `model/massprops.rs` (exakt)","OK","—","—")
r("N-02",A,"Entformung, Krümmung, Wanddicke, Durchdringung, Spiel",B,"Basis","s. N-01","—","`analysis.rs`, `assembly::interference`, `clearance` (verifiziert)","T","Reflexion/Streifen, gespeicherte Analyse-KEs ungeprüft","—","—") if False else None
r("N-02",A,"Analysen","Entformung, Krümmung, Wanddicke, Durchdringung, Spiel",B,"Basis",L("fundamentals/fundamentals/To_Perform_a_Draft_Check_on_a_Part.html"),"`app/analysis.rs`, `model::assembly::interference`, `clearance`","T","Reflexions-/Streifenanalyse, Analyse-KEs nicht gefunden","—")
r("N-03",A,"BMX","Analyse-KEs, Sensitivität, Optimierung",B,"Erweiterung (BMX)","URL nicht verifiziert","nicht gefunden","F","—","—")
# ---------------- 21 Mechanismus
A="21 Mechanismus"
r("C-01",A,"Gelenke","Stift, Schieber, Zylinder, Kugel, starr, planar",B,"Basis",L("assembly/asm/About_Predefined_Constraint_Sets.html"),"`JointKind` (`model/mechanism.rs`); Tests `tests/mechanism.rs`","P","—","—")
r("C-02",A,"Gelenke","Lager, Kardan, 6DOF, Schweißen (KS), Schlitz",B,"Basis",L("assembly/asm/About_Predefined_Constraint_Sets.html"),"nicht in `JointKind`","F","—","—")
r("C-03",A,"Kopplungen","Zahnrad, Zahnstange, Kurvenscheibe",B,"Basis","—","README Mechanismus; `model/mechanism.rs`","P","Riemen, 3D-Kontakt fehlen","—")
r("C-04",A,"Dynamik","Federn, Dämpfer, Kräfte, Gravitation, Reaktionskräfte",B,"Erweiterung (Mechanism Dynamics)","URL nicht verifiziert","nur Kinematik (README)","F","—","—")
# ---------------- 22 Simulation
A="22 Simulation"
r("Q-01",A,"Struktur/thermisch/modal (Live)","Voxel-basierte Schnellsimulation",B,"Creo Simulation Live (Ansys)","URL nicht verifiziert","`model/sim.rs` `StudyKind`, `src/sim/*`; Tests `tests/simulation_accuracy.rs`","T","Voxelnetz, keine Volumen-/Schalen-/Balkenelemente nach Creo Simulate","—")
r("Q-02",A,"Creo Simulate","lineare/nichtlineare Statik, Kontakt, Beulen, Ermüdung, Frequenz/Zeit/Zufall",B,"Erweiterung (Creo Simulate) / separates Produkt (Ansys)","URL nicht verifiziert","Kontakt/Beulen/Ermüdung nicht gefunden","F","—","—")
# ---------------- 23 CAM
A="23 CAM"
r("X-01",A,"Fräsen","Planen, Bohren, Schruppen, Kontur, Parallel (3-Achs)",B,"Erweiterung (Creo NC)","URL nicht verifiziert","`cam::OpKind`, `cam/generate.rs`, `cam/sim.rs`; Tests `tests/cam.rs`","P","—","—")
r("X-02",A,"Drehen, Mill-Turn, Drahterodieren, 4/5-Achs, Postprozessoren",B,"Erweiterung","URL nicht verifiziert","`MachineKind {Router, Mill}`; Controller-Ausgabe in `cam/machines.rs`","F","Drehen/Draht/5-Achs fehlen","—","—") if False else None
r("X-02",A,"Weitere Verfahren","Drehen, Mill-Turn, Drahterodieren, 4/5-Achs",B,"Erweiterung (Creo NC)","URL nicht verifiziert","`MachineKind {Router, Mill}`","F","—","—")
# ---------------- 24 Formenbau
A="24 Formenbau"
r("O-01",A,"Werkzeug","Schrumpfung, ebene Trennfläche, Anguss, Kühlung, geöffnete Hälften",B,"Erweiterung (Mold)","URL nicht verifiziert","`apps/mould.rs`, `apps/mold.rs`, `app/formenbau.rs`; Tests `tests/mould.rs`","P","—","—")
r("O-02",A,"Werkzeug","freie Trennflächen, Schieber, Heber, Elektroden, Moldbase",B,"Erweiterung (Mold/EMX)","URL nicht verifiziert","README: keine Schieber/Heber","F","—","—")
# ---------------- 25 Rahmen/Rohr/Kabel
A="25 Rahmen, Rohr, Kabel"
r("I-01",A,"Rahmen (AFX)","Profile, Gehrungen, Zuschnittliste",B,"Erweiterung (AFX)",L("advanced_framework/About_AFX_Connectors.html","AFX-Themen"),"IMPLEMENTATION_PROGRESS: „Not started“; Schweißen `model/weld.rs` vorhanden","F","—","—")
r("I-02",A,"Rohrleitungen / Kabelbäume","",B,"Erweiterung (Piping / Cabling)","URL nicht verifiziert","nicht gefunden","F","—","—")
# ---------------- 26 Composites/Gitter/generativ
A="26 Composites, Gitter, Generativ"
r("G-01",A,"Lattice","CAD-Gitter",B,"Erweiterung","URL nicht verifiziert","Gitter nur als Slicer-Füllung (`slicer/config.rs`)","F","—","—")
r("G-02",A,"Topologieoptimierung","",B,"Erweiterung (GTO)","URL nicht verifiziert","`apps/topopt.rs`","?","—","—")
r("G-03",A,"Composites","Lagen, Drapieren",B,"Erweiterung (Composite)","URL nicht verifiziert","nicht gefunden","F","—","—")
# ---------------- 27 Austausch
A="27 Import/Export"
r("J-01",A,"STEP","AP214 exakt, Import",B,"Basis",L("data_exchange/interface/About_Interface_Capabilities.html"),"`model/step_export.rs`, `step_import.rs`; Tests `tests/step_exact.rs`, `tests/step_import.rs`","OK","Import als tessellierte Import-Features","—")
r("J-02",A,"Formate","STL, OBJ, 3MF, PLY, VRML, glTF, DXF, PDF, SVG",B,"Basis","s. J-01","IMPLEMENTATION_PROGRESS §5; Tests `tests/export_formats.rs`","P","—","—")
r("J-03",A,"Formate","IGES, Parasolid, JT, ACIS, Fremd-CAD nativ",B,"Basis / Interface-Erweiterungen",L("data_exchange/atb/About_Associative_Topology_Bus_Capabilities.html"),"IGES: nicht implementiert; Parasolid/JT/nativ: proprietär (IMPLEMENTATION_PROGRESS)","X","proprietäre SDKs","IGES 5.3 nach öffentlicher Spezifikation")
r("J-04",A,"Import DataDoctor / ATB","",B,"Basis",L("data_exchange/atb/About_Associative_Topology_Bus_Capabilities.html"),"nicht vorhanden","F","—","—")
# ---------------- 28-30
A="28 Darstellung"
r("Rn-01",A,"Rendering","Raytracing, HDRI, Erscheinungsbilder",B,"Basis (Render Studio)","URL nicht verifiziert","`apps/raytrace.rs`; `Appearance`, `feature_colors`","T","Decals/Mapping/Tiefenschärfe nicht gefunden","—")
A="29 Bedienung & Automatisierung"
r("U-01",A,"API","MCP-Server, CLI, Makros (JSON)",B,"Basis (Toolkit separat lizenziert)","—","`src/mcp.rs`, `bin/solidwork-cli.rs`, `.swmacro`; Tests `tests/mcp_server.rs`, `tests/cli.rs`","OK","—","—")
r("U-02",A,"Mapkeys, Trail-Dateien","",B,"Basis",L("fundamentals/fundamentals/fundamentals_configuration_options.html"),"keine Mapkeys; `home_trail` (Test `tests/home_trail.rs`) betrifft UI-Verlauf","?","—","—")
r("U-03",A,"Suchwerkzeug, Referenzviewer, Modellplayer","",B,"Basis","—","Werkzeuge-Tab-Dialoge (`toolsdlg.rs`)","?","—","—")
A="30 Qualität, PDM, ECAD"
r("Pd-01",A,"PDM","Revisionen, Check-out, Freigabe",B,"Windchill (separates Produkt)","—","`src/pdm.rs`; Tests `tests/pdm.rs`","OK","eigene Ablage, keine Windchill-Anbindung","—")
r("Pd-02",A,"ModelCHECK","Prüfregeln, Batch",B,"Basis",L("model_analysis/modelcheck/To_Configure_ModelCHECK.html"),"nicht gefunden","F","—","—")
r("Pd-03",A,"ECAD–MCAD","IDX/EDMD",B,"Basis (ECAD-MCAD Collaboration)","URL nicht verifiziert","KiCad-Austausch (`pcb/`); IDX nicht verifiziert","?","—","—")

rows=[x for x in rows]
out=[]
out.append("""# Creo Parametric 12 – Funktionsmatrix für SolidWork

Vergleichsbasis: **Creo Parametric 12** (Hilfe `support.ptc.com/help/creo/creo_pma/r12/usascii/`).
Untersuchter Stand: Commit `7f44878` (Branch `release/1.4.0-beta.1`) **mit** 242 nicht
eingecheckten Änderungen im Arbeitsbaum (vom Benutzer, unverändert übernommen), Audit am
2026-12-20. Erzeugt aus `docs/creo_matrix_source.py`; Änderungen dort vornehmen.

## Lesehilfe

* **Status**: vorhanden und geprüft · vorhanden, Prüfung ausstehend · teilweise implementiert ·
  Backend vorhanden, Oberfläche fehlt · Oberfläche vorhanden, Ausführung fehlt · fehlt ·
  unklar, weitere Untersuchung erforderlich · externe Voraussetzung.
* **„vorhanden und geprüft“** nur, wenn Datenmodell, Ausführungspfad und ein automatischer
  Test benannt sind. **„vorhanden, Prüfung ausstehend“**: Datenmodell und Ausführungspfad
  gefunden, aber kein Test gefunden, der genau diese Unterfunktion prüft.
* **„fehlt“** nennt die geprüften Orte. Geprüft wurden jeweils das Datenmodell
  (`src/model/features.rs`, `sketch/sketch.rs`, `model/assembly.rs`, `model/drawing.rs`,
  `model/mechanism.rs`, `model/sheet.rs`), der Regenerierungspfad (`src/model/regen.rs`) und eine
  Schlüsselwortsuche über `src/` (deutsche und englische Begriffe). Eine Schlüsselwortsuche allein
  gilt nicht als Beleg.
* **Lizenz**: „Basis“ = Creo Parametric Grundlizenz; „Erweiterung (…)“ = kostenpflichtige
  Creo-Erweiterung; „separates Produkt“ = anderes Produkt (Windchill, Ansys, Mathcad, Creo View …).
  Die Lizenzzuordnung stammt aus der Hilfe, wo sie dort genannt ist (z. B. GDT_ENTERPRISE),
  sonst aus der Produktgliederung der Hilfe; sie ist **nicht** gegen PTC-Preislisten geprüft.
* **Quelle**: Links sind auf `support.ptc.com/…/r12/usascii/` über Suchergebnisse ermittelt;
  einzeln abgerufen und gelesen wurden nur die Datum-Plane- und Round-Transition-Seiten.
  „URL nicht verifiziert“ heißt: Fähigkeit ist aus der Creo-Hilfe bekannt, die genaue r12-Seite
  ist noch nachzutragen.
* Es wird **keine** Kompatibilitätsquote angegeben: Umfang und Gewichtung sind nicht definiert.

## Abgrenzung der Produkte

| Produkt | Rolle im Vergleich |
|---|---|
| Creo Parametric 12 | Vergleichsbasis (Grundlizenz + Erweiterungen getrennt gekennzeichnet) |
| Creo Direct / Creo Elements/Direct | nicht verglichen; nur Import (ATB) relevant |
| Creo View | nicht verglichen (Viewer); 3D-PDF/Visualisierung zählt zu Parametric-Export |
| Creo Schematics | nicht verglichen; nur Schnittstelle zu Kabel/Rohr (Erweiterungen) |
| Windchill | PDM-Server; Creo liefert Workspace-Client, Windchill Versionierung/Freigabe/Rollen |
| Mathcad | Berechnungsblätter; Creo liefert nur die Parameterkopplung |
| Ansys / Creo Simulation Live / Creo Simulate | Solver; Creo liefert Modell, Lasten, Netz-Übergabe |

""")
cols=["ID","Bereich","Funktion","Unterfunktion","Creo","Lizenz","Quelle","SolidWork-Codebeleg","Status","Einschränkung","Abnahmekriterium"]
cur=None
for row in rows:
    if row[1]!=cur:
        cur=row[1]
        out.append(f"\n## {cur}\n\n| "+" | ".join(cols)+" |\n|"+"---|"*len(cols))
    out.append("| "+" | ".join(str(c).replace("|","\\|") for c in row)+" |")
from collections import Counter
c=Counter(x[8] for x in rows)
out.append("\n## Zählung (nur Orientierung, keine Kompatibilitätsquote)\n\n| Status | Zeilen |\n|---|---|")
for k,v in S.items():
    out.append(f"| {v} | {c.get(v,0)} |")
out.append(f"| **gesamt** | {len(rows)} |")
open(sys.argv[1],'w').write("\n".join(out)+"\n")
print(len(rows), c)

# ---------------------------------------------------------------- Differenzliste
if len(sys.argv) > 2:
    prio = {  # Arbeitspaket aus CREO_IMPLEMENTATION_PLAN.md und Priorität (1 = zuerst)
        "K-10": ("AP-1", 1), "V-01": ("AP-1", 1), "K-01": ("AP-2", 2), "K-09": ("AP-2", 2),
        "D-09": ("AP-3", 2), "D-11": ("AP-3", 2), "D-12": ("AP-3", 3), "D-14": ("AP-3", 3), "D-15": ("AP-3", 2), "D-16": ("AP-1", 2),
        "P-01": ("AP-4", 2), "P-02": ("AP-4", 3), "P-05": ("AP-4", 2), "P-06": ("AP-4", 3), "P-07": ("AP-4", 2),
        "E-03": ("AP-5", 2), "E-04": ("AP-5", 2), "E-06": ("AP-5", 3),
        "H-02": ("AP-6", 2), "H-03": ("AP-6", 2), "H-05": ("AP-6", 3), "H-06": ("AP-6", 3), "H-07": ("AP-6", 4),
        "R-02": ("AP-7", 3), "R-04": ("AP-7", 3), "R-06": ("AP-7", 4),
        "M-02": ("AP-8", 2), "M-03": ("AP-8", 3), "M-04": ("AP-8", 2), "M-05": ("AP-8", 4),
        "Z-02": ("AP-9", 3), "Z-03": ("AP-9", 3), "Z-05": ("AP-9", 3), "Z-06": ("AP-9", 4),
        "B-04": ("AP-10", 3), "B-05": ("AP-10", 4), "B-06": ("AP-10", 3),
        "S-03": ("AP-11", 3), "S-05": ("AP-11", 3), "S-07": ("AP-11", 4), "S-08": ("AP-11", 4),
        "W-02": ("AP-12", 2), "W-11": ("AP-12", 2), "W-13": ("AP-12", 3),
        "A-02": ("AP-13", 2), "A-13": ("AP-13", 3), "A-11": ("AP-13", 4), "C-02": ("AP-13", 4),
        "V-05": ("AP-14", 3),
    }
    g = []
    g.append("""# Creo Parametric 12 – belegte Lücken in SolidWork

Nur belegte fehlende oder eingeschränkte Fähigkeiten (Status „fehlt“, „teilweise implementiert“,
„externe Voraussetzung“ in [CREO_FEATURE_MATRIX.md](CREO_FEATURE_MATRIX.md)); Zeilen mit
„unklar“ oder „Prüfung ausstehend“ stehen **nicht** hier. Erzeugt aus `docs/creo_matrix_source.py`.

Stand 2026-12-20, Commit `7f44878` + Arbeitsbaum.

## Gefundene Fehler (vor Funktionslücken)

| ID | Befund | Beleg | Stand |
|---|---|---|---|
| G-001 | **Stille Referenzumbindung**: eine Flächen- oder Kantenreferenz wurde nur über „nächste Fläche mit gleicher Normale“ aufgelöst (`Topology::match_face`, `match_chain` ohne Abstandsgrenze und ohne Eigentümer). Wurde das Eltern-KE unterdrückt oder gelöscht, setzte sich das Kind ohne Fehlermeldung auf eine andere Fläche (Reproduktion: Block auf Boss-Deckfläche; Boss unterdrückt → Block landet auf der Grundplatte, z 40 → 20). Betroffen außerhalb der App-Funktion „Unterdrücken mit Kindern“: Löschen, Familientabelle, MCP `suppress_features`, fehlgeschlagene Eltern. | `tests/reference_owners.rs` | **behoben** (Eigentümer wird gespeichert; Kind meldet „Referenz fehlt“); alte Dateien s. G-003 |
| G-002 | `tests/export_formats.rs`, `tests/flex_direct.rs` nutzten feste Temp-Verzeichnisse und schlugen bei gleichzeitigen Testläufen fehl | Fehlschlag im Parallellauf, einzeln grün | **behoben** (prozessspezifische Verzeichnisse) |
| G-003 | Referenzen in vorhandenen Dateien haben keinen Eigentümer; für sie bestand G-001 weiter | `FaceRef::owner == None` | **behoben**: `regen::anchor_references` trägt beim Öffnen (App `read_part`, MCP `open_model`) die Eigentümer nach, so wie die Regeneration die Referenz bisher auflöste; Geometrie unverändert (Tests `old_files_get_their_owners_when_opened`, `opening_an_old_file_through_mcp_anchors_its_references`). Nicht erfasst: unterdrückte Features beim Öffnen, Baugruppenreferenzen auf Komponentenflächen (`.swasm`) |
| G-004 | Zwei Flächen **desselben** Features mit gleicher Normale (z. B. zwei Deckflächen eines Mehrbereichsprofils) wurden nur nach Lage unterschieden | `Topology::match_ref` | **behoben für Profil- und Drehkörper**: Erzeugerschlüssel je Fläche (AP-1c), `tests/topological_naming.rs`; offen für Flächen aus Rundungen/Schalen/Booleschen Splits |
| G-005 | **Gekrümmte Referenzen nach Maßänderung verloren**: Flächen-Referenzen auf Zylinder/Kegel wurden nur über `Topology::match_surface` mit fester Toleranz (0,1 % der Diagonale) gefunden. Wächst z. B. der Durchmesser eines Bolzens, liegt der gespeicherte Punkt neben der Fläche → kosmetisches Gewinde „Gewindefläche nicht gefunden“; gleiches Muster bei Simulations-Randbedingungen und Baugruppen-Constraints auf Zylinderflächen | `tests/datum_axes_points.rs::thread_follows_its_hole_when_the_diameter_grows` (schlug vor der Korrektur fehl) | **behoben**: `Topology::match_surface_ref` sucht zuerst unter den gekrümmten Flächen des Eigentümer-KEs (`model/regen.rs` Gewinde, `model/sim.rs`, `model/assembly.rs`) |
| G-006 | Endreferenzen der Tiefe „Bis ausgewählte“ (`ExtrudeDef::to_ref`, `HoleDef::depth_ref`) fehlten in `FeatureKind::references()` → Endebene erschien nicht als Eltern-KE (Warnung beim Löschen/Unterdrücken fehlte) | Codeprüfung `features.rs::references` | **behoben** (nur solange die Tiefenoption sie nutzt); Test `tests/depth_options.rs::side_two_up_to_a_plane_or_a_point` |
| G-007 | **Schale ließ den Speicher volllaufen**: Steht ein Element bündig über eine Kante über (Zapfen auf +X, z −5…5, Quader z 0…20), treffen an einer Ecke zwei Flächen derselben Ebene mit entgegengesetzten Normalen zusammen. Der Ebenenversatz (`builders::move_planes`) verlangt dort x = 18 und x = 22 zugleich und erzeugte Dreiecke 2 mm neben ihrer eigenen Ebene; der BSP-Aufbau (`csg::Bsp::build`) endete mit solchen Polygonen nie (über 1,6 GB in Sekunden, App friert ein) | `tests/shell_options.rs::overhanging_boss_is_an_error_not_a_hang` | **behoben**: (1) `Bsp::build`/`new_par` legen das ebenengebende Polygon immer im eigenen Knoten ab → Aufbau endet garantiert, für gültige Geometrie unverändert; (2) `builders::move_planes_checked` prüft den Restfehler je Ecke; (3) scheitert der Ebenenversatz, baut die Schale die Wand aus konvexen Stücken (`builders::shell_walls`: Säule je Flächenpolygon, Gehrungsstück je Kante, Eckstück je Ecke; Teil ∩ Wand), `RegenResult::shell_fallback`. Wo der Ebenenversatz gilt, liefern beide Verfahren dasselbe Volumen (Quader, L, gefaste Kontur, Zylinder, Einzeldicke, nach außen; `tests/shell_walls.rs`); am Überstand hält jede Ecke der Höhlung ≥ Wanddicke Abstand zu jeder behaltenen Fläche. Die Schräge nutzt den geprüften Versatz und meldet unlösbare Ecken |

## Funktionslücken

| Matrix-ID | Bereich | Funktion / Unterfunktion | Status | Lizenz | Einschränkung / geprüfte Orte | Paket | Prio |
|---|---|---|---|---|---|---|---|""")
    keep = {S['F'], S['T'], S['X']}
    for row in rows:
        if row[8] in keep:
            ap, pr = prio.get(row[0], ("AP-15", 5))
            lim = row[9] if row[9] not in ("—", "") else row[7]
            g.append("| " + " | ".join(str(c).replace("|", "\\|") for c in (row[0], row[1], f"{row[2]} – {row[3]}", row[8], row[5], lim, ap, pr)) + " |")
    g.append("""
Prio 1 = Datenverlust/Fehlverhalten, 2 = gemeinsame Grundlage oder häufiges Modellierungsdetail,
3 = vollständiger Arbeitsablauf, 4 = Spezialfunktion, 5 = Erweiterung/separates Produkt
(noch keinem Paket zugeordnet). Paket = Arbeitspaket in
[CREO_IMPLEMENTATION_PLAN.md](CREO_IMPLEMENTATION_PLAN.md).
""")
    open(sys.argv[2], 'w').write("\n".join(g) + "\n")
