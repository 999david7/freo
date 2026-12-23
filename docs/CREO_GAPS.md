# Creo Parametric 12 – belegte Lücken in SolidWork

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
|---|---|---|---|---|---|---|---|
| K-01 | 1 Geometriekern | Modellgenauigkeit – absolut / relativ, je Teil | fehlt | Basis | Toleranzen sind im Code verteilt, nicht je Modell einstellbar | AP-2 | 2 |
| K-02 | 1 Geometriekern | Einheiten – Einheitensystem wechseln (umrechnen / interpretieren) | fehlt | Basis | kein Einheitenwechsel eines Modells | AP-15 | 5 |
| K-03 | 1 Geometriekern | Exakte Geometrie – Analytische Flächen (Ebene, Zylinder, Kegel, Kugel, Torus) je Flächentag | teilweise implementiert | Basis | Volumenmodell ist Polygon-BSP; exakte Flächen werden nachträglich zugeordnet (KERNEL_ROADMAP Stufe 3 nur 3a/3b) | AP-15 | 5 |
| K-04 | 1 Geometriekern | NURBS – NURBS-Darstellung und Bearbeitung | teilweise implementiert | Basis | keine NURBS-Flächenbearbeitung durch den Benutzer; Freiformflächen werden facettiert (README Scope) | AP-15 | 5 |
| K-05 | 1 Geometriekern | Getrimmte Flächen – Trimmed faces, pcurves | teilweise implementiert | Basis | nur für Schnittkurven/Analyse, nicht als Modellierungsbasis | AP-15 | 5 |
| K-09 | 1 Geometriekern | Geometrieheilung – kleine Kanten, Splitterflächen, Spalte | fehlt | Basis | Heilung nur diagnostisch | AP-2 | 2 |
| K-10 | 1 Geometriekern | Stabile Flächen-/Kantenidentität – Referenzen nach Änderung vorgeschalteter Maße, Unterdrücken, Löschen | teilweise implementiert | Basis | keine Schlüssel für Flächen aus Booleschen Splits, Formschrägen, Zug-/Verbund-KEs und Übergangs-Eckblends; Referenzen aus älteren Dateien auf Schaleninnenflächen tragen noch den Eigentümer des Ausgangs-KE und werden beim Öffnen nicht umgeschrieben; alte Dateien werden beim Öffnen verankert (`regen::anchor_references`) | AP-1 | 1 |
| K-11 | 1 Geometriekern | Darstellung vs. Geometrie – Tessellation getrennt von maßgeblicher Geometrie | teilweise implementiert | Basis | Zeichnungsansichten zeigen Facettensilhouetten (README Scope) | AP-15 | 5 |
| D-11 | 2 Bezugselemente | Bezugspunkt – Auf Kurve (Verhältnis/Länge), auf Fläche, Schnitt, Versatz | teilweise implementiert | Basis | Punkt auf Fläche, Kurvenschnitt, Versatz von Punkt, Mittelpunkt fehlen; Kantenrichtung („Anfang“) = gespeicherte Kettenrichtung | AP-3 | 2 |
| D-12 | 2 Bezugselemente | Bezugspunkt – Versatz-KS kartesisch/zylindrisch/sphärisch, Punkttabelle, Datei | teilweise implementiert | Basis | je Feature ein Punkt (keine Punkttabelle), kein Import aus Datei | AP-3 | 3 |
| D-14 | 2 Bezugselemente | Bezugskurve – Aus Gleichung, aus Datei, auf Fläche | fehlt | Basis | nicht vorhanden | AP-3 | 3 |
| D-15 | 2 Bezugselemente | Koordinatensystem – Versatz/Drehung zu BASIS | teilweise implementiert | Basis | keine referenzierte Lage (Ursprung auf Punkt, Achsen an Kanten) | AP-3 | 2 |
| D-16 | 2 Bezugselemente | Referenzersetzung – Referenzen eines Features neu wählen | teilweise implementiert | Basis | Bezugspunkt-Listen (`points: Vec<u64>`) und Skizzenreferenzen werden nicht ersetzt; keine Hervorhebung der alten Referenz im Grafikfenster; „Ersetzen durch Kopie/Pfad“-Varianten aus Creo fehlen | AP-1 | 2 |
| S-03 | 3 Skizzierer | Bedingungen – Gleiche Krümmung (G2) / Spline-Endbedingungen | fehlt | Basis | kein `SkCType` dafür; Suche „curv“ in `sketch/` | AP-11 | 3 |
| S-05 | 3 Skizzierer | Bemaßung – Bogenlänge, Spline-Tangentenwinkel, Krümmungsmaß | fehlt | Basis | `arc_length` nur in 2D-Konstruktion (`draft/de.rs`), nicht im 3D-Skizzierer-Solver | AP-11 | 3 |
| S-07 | 3 Skizzierer | Text – Text entlang Kurve, parameterabhängig | fehlt | Basis | `SkText` (Font, Verhältnis, Neigung); kein Kurvenbezug, kein &param | AP-11 | 4 |
| S-08 | 3 Skizzierer | Krümmungsdarstellung – Krümmungskamm für Splines | fehlt | Basis | nicht gefunden (`curvature_comb`, „Krümmung“) | AP-11 | 4 |
| P-02 | 4 Parameter & Beziehungen | Einheiten – Einheiten an Real-Parametern, Dimensionsprüfung | teilweise implementiert | Basis | keine Einheitenprüfung von Bemaßungsfeldern (Länge vs. Winkel an KE-Maßen); Modelleinheitensystem fest mmNs (kein Wechsel auf inch lbm s); reine Zahlen passen sich in Summen an; Parametertabelle zeigt den Wert so, wie er eingegeben wurde | AP-4 | 3 |
| P-06 | 4 Parameter & Beziehungen | Parametrische Notizen – &NAME in Zeichnungsnotizen | teilweise implementiert | Basis | Notizen zeigen Werte, sind aber nicht editierbar verknüpft (kein Ändern des Parameters aus der Notiz); Zahlformat = Nachkommastellen der Zeichnung; Systemnamen-Liste unvollständig (z. B. &type, &format fehlen) | AP-4 | 3 |
| P-06 | 4 Parameter & Beziehungen | Pro/PROGRAM – bedingte Feature-/Komponentenexistenz, Eingaben | fehlt | Basis | nicht vorhanden (Familientabelle kann Features ein/aus) | AP-4 | 3 |
| E-03 | 5 Extrusion, Drehung, Rippe | Profil – Tiefe „Durch bis“ (Through Until) | teilweise implementiert | Basis | nur ebene und zylindrische Zielflächen (keine Freiform/Kegel); Zylinder von außen: Schnitt mit Zylinder + „Schatten“-Halbraum, gilt für Zylinderachse quer zur Profilrichtung | AP-5 | 2 |
| E-04 | 5 Extrusion, Drehung, Rippe | Profil – Seite 2 unabhängig (alle Tiefenoptionen) | teilweise implementiert | Basis | Seite 2 „Durch bis“ fehlt | AP-5 | 2 |
| E-06 | 5 Extrusion, Drehung, Rippe | Drehen – Winkel, symmetrisch, Fläche | teilweise implementiert | Basis | kein „bis ausgewählt“ für Drehwinkel | AP-5 | 3 |
| E-07 | 5 Extrusion, Drehung, Rippe | Drehen – Achse außerhalb der Skizze (Achse oder Kante), Bis ausgewählt, Dünn (mittig/einseitig), offener Halbschnitt | teilweise implementiert | Basis | dünne Querschnitte ohne exakte Flächen (facettiert); Einseitig-Dünn nur für eine zusammenhängende Kette; Bis ausgewählt nicht für Flächen, die die Achse nicht enthalten | AP-15 | 5 |
| Z-02 | 6 Zug, Verbund, Helix | Zug – variabler Querschnitt mit trajpar, mehrere Leitkurven | teilweise implementiert | Basis | nur normaler Zug (nicht Volumenzug/Zug-Verbund); Zusatzleitkurven nur in der Ebene der Hauptleitkurve; keine Orientierungsoptionen (Z-03); Querschnitt darf Kontur-/Punktzahl nicht ändern; zwischen Stationen linear | AP-9 | 3 |
| Z-03 | 6 Zug, Verbund, Helix | Zug – Orientierung (Normal zu Leitkurve/Projektion/konstante Normale) | teilweise implementiert | Basis | nur normaler Zug; Richtung nicht als Kante; horizontale/vertikale Steuerung „Normal zu Fläche“ fehlt (Automatisch und X-Leitkurve vorhanden); Leitkurven sind eben, daher wirkt „Normal zu Projektion“ nur mit einer Richtung in oder schräg zur Leitkurvenebene anders als normal zur Leitkurve | AP-9 | 3 |
| Z-06 | 6 Zug, Verbund, Helix | Helix – Volumenhelix | teilweise implementiert | Basis | nur konvexe Werkzeuge (Scheibe, Kugel, Kegel mit Kontur an der Achse); Werkzeugachse liegt in der Meridianebene, keine Neigungs-/Orientierungsoptionen; Hüllennäherung zwischen Lagen; Rechenzeit ~1 s je 2 Windungen (Debug) | AP-9 | 4 |
| R-02 | 7 Rundung, Fase | Rundung – variabler Radius | teilweise implementiert | Basis | keine Zwischenradien an Kantenpositionen | AP-7 | 3 |
| R-04 | 7 Rundung, Fase | Rundung – Übergänge: Stop at Reference, Intersect, Patch, Blend, Continue, Round Only | teilweise implementiert | Basis | nur Kugelecke/Eckfase | AP-7 | 3 |
| R-06 | 7 Rundung, Fase | Rundung – Gehrung an Ecken zweier gerundeter Kanten (Ecke mit zwei Rundungen) | teilweise implementiert | Basis | nicht Creos Standardverhalten (dort Übergangstypen); Gehrung exakt nur, wenn beide Kanten eine gemeinsame Fläche und gleichen Radius haben; Ecken mit drei Rundungen weiter über Eckblends; exakter B-rep-Pfad bei Gehrung abgeschaltet; nur Kreisquerschnitt bekommt die feinere Teilung | AP-7 | 4 |
| R-06 | 7 Rundung, Fase | Automatische Rundung – Auto Round (konvex/konkav) | fehlt | Basis | nicht gefunden | AP-7 | 4 |
| H-03 | 8 Schale, Versatz, Schräge | Schale – ausgeschlossene Flächen (Teilschale) | teilweise implementiert | Basis | Ausschluss wirkt je materialhinzufügendem KE, nicht je Einzelfläche; Optionen konvexe/konkave Ecke fehlen; nicht mit „Nach außen“ | AP-6 | 2 |
| H-05 | 8 Schale, Versatz, Schräge | Zugschräge – Scharnierebene, konstanter/variabler Winkel | teilweise implementiert | Basis | nur Anfang/Ende-Winkel | AP-6 | 3 |
| H-06 | 8 Schale, Versatz, Schräge | Zugschräge – getrennte Entformungsrichtung, geteilte Schräge, zwei Scharniere | fehlt | Basis | nicht in `DraftDef` | AP-6 | 3 |
| H-07 | 8 Schale, Versatz, Schräge | Zugschräge – variable Entformungsrichtung | fehlt | Basis | nicht vorhanden | AP-6 | 4 |
| B-04 | 9 Bohrung, Gewinde | Gewinde – Normreihen ISO grob/fein, UNC, UNF, Rohrgewinde | teilweise implementiert | Basis | kein UNF/Rohrgewinde in Bohrung | AP-10 | 3 |
| B-05 | 9 Bohrung, Gewinde | Bohrung – eigene Bohrungstabellen | fehlt | Basis | nicht vorhanden | AP-10 | 4 |
| B-06 | 9 Bohrung, Gewinde | Kosmetisches Gewinde – auf Zylinderfläche, Zeichnungsdarstellung | teilweise implementiert | Basis | Zeichnungsdarstellung ungeprüft | AP-10 | 3 |
| F-02 | 11 Flächenmodellierung | Berandungsverbund – Kurven in zwei Richtungen, Randbedingungen frei/tangential/Krümmung/normal, Streckfaktor | fehlt | Basis | geprüft: `SurfOp`, `model/surfaces.rs` (Kopf), Suche „boundary“ | AP-15 | 5 |
| Y-01 | 12 Style, Freestyle, Warp | Style – Kurven, G1/G2/G3-Anschlüsse | teilweise implementiert | Basis | Höhenfeld-Patch, keine Style-Kurven/Anschlüsse | AP-15 | 5 |
| Y-03 | 12 Style, Freestyle, Warp | Warp – Warp, Stretch, Bend, Twist, Spine | fehlt | Basis | kein Feature (Treffer nur im Slicer) | AP-15 | 5 |
| V-01 | 13 Featureverwaltung | Unterdrücken – mit Kindern | teilweise implementiert | Basis | Kinderermittlung in der App heuristisch (8 % Toleranz); Familientabelle/MCP-Unterdrücken ohne Kinder → jetzt Fehler „Referenz fehlt“ statt stiller Umbindung | AP-1 | 1 |
| V-05 | 13 Featureverwaltung | Featuregruppen –  | fehlt | Basis | kein Gruppen-Feld in `ModelData` | AP-14 | 3 |
| A-02 | 14 Baugruppen | Platzierung – tangential, zentriert, koplanar, orientiert | fehlt | Basis | nicht in `AsmCType` | AP-13 | 2 |
| A-11 | 15 Top-Down | Shrinkwrap – facettiert | teilweise implementiert | Basis | nur facettierter Körper, keine Flächenteilmenge/zusammengeführter Körper | AP-13 | 4 |
| A-13 | 15 Top-Down | Vereinfachte Darstellungen –  | fehlt | Basis | nicht gefunden | AP-13 | 3 |
| L-02 | 16 Blech | Freistiche – Biegefreistich Rechteck/rund; getrennt je Seite; Eckfreistiche | teilweise implementiert | Basis | Eckfreistiche, Rip/Stretch/Obround, je Seite fehlen | AP-15 | 5 |
| L-03 | 16 Blech | Biegetabellen – Biegetabelle, Y-Faktor | fehlt | Basis | nur K-Faktor | AP-15 | 5 |
| L-04 | 16 Blech | Umwandeln – Volumen → Blech, Twist-Wand, gezogene Flansche | fehlt | Basis | nicht gefunden | AP-15 | 5 |
| W-02 | 17 Zeichnungsansichten | Ansichten – Hilfs-, gedrehte, Teil-, Halb-, unterbrochene Ansicht | fehlt | Basis | nicht in `ViewKind`/`DrawView` | AP-12 | 2 |
| W-11 | 18 Zeichnungsdetails | Maße – Winkel, Ordinaten, Bogenlänge, Koordinaten | fehlt | Basis | nicht in `DimType` | AP-12 | 2 |
| W-13 | 18 Zeichnungsdetails | Tabellen – Wiederholbereiche, Filter, Sortierung | fehlt | Basis | nur BOM-Tabelle (`BomCol`) | AP-12 | 3 |
| T-03 | 19 MBD | AP242 PMI – Import/Export | fehlt | Basis (Interface) | `step_import.rs` erwähnt AP242; PMI nicht gelesen (IMPLEMENTATION_PROGRESS „Next steps“) | AP-15 | 5 |
| N-02 | 20 Analyse | Analysen – Entformung, Krümmung, Wanddicke, Durchdringung, Spiel | teilweise implementiert | Basis | Reflexions-/Streifenanalyse, Analyse-KEs nicht gefunden | AP-15 | 5 |
| N-03 | 20 Analyse | BMX – Analyse-KEs, Sensitivität, Optimierung | fehlt | Erweiterung (BMX) | nicht gefunden | AP-15 | 5 |
| C-02 | 21 Mechanismus | Gelenke – Lager, Kardan, 6DOF, Schweißen (KS), Schlitz | fehlt | Basis | nicht in `JointKind` | AP-13 | 4 |
| C-04 | 21 Mechanismus | Dynamik – Federn, Dämpfer, Kräfte, Gravitation, Reaktionskräfte | fehlt | Erweiterung (Mechanism Dynamics) | nur Kinematik (README) | AP-15 | 5 |
| Q-01 | 22 Simulation | Struktur/thermisch/modal (Live) – Voxel-basierte Schnellsimulation | teilweise implementiert | Creo Simulation Live (Ansys) | Voxelnetz, keine Volumen-/Schalen-/Balkenelemente nach Creo Simulate | AP-15 | 5 |
| Q-02 | 22 Simulation | Creo Simulate – lineare/nichtlineare Statik, Kontakt, Beulen, Ermüdung, Frequenz/Zeit/Zufall | fehlt | Erweiterung (Creo Simulate) / separates Produkt (Ansys) | Kontakt/Beulen/Ermüdung nicht gefunden | AP-15 | 5 |
| X-02 | 23 CAM | Weitere Verfahren – Drehen, Mill-Turn, Drahterodieren, 4/5-Achs | fehlt | Erweiterung (Creo NC) | `MachineKind {Router, Mill}` | AP-15 | 5 |
| O-02 | 24 Formenbau | Werkzeug – freie Trennflächen, Schieber, Heber, Elektroden, Moldbase | fehlt | Erweiterung (Mold/EMX) | README: keine Schieber/Heber | AP-15 | 5 |
| I-01 | 25 Rahmen, Rohr, Kabel | Rahmen (AFX) – Profile, Gehrungen, Zuschnittliste | fehlt | Erweiterung (AFX) | IMPLEMENTATION_PROGRESS: „Not started“; Schweißen `model/weld.rs` vorhanden | AP-15 | 5 |
| I-02 | 25 Rahmen, Rohr, Kabel | Rohrleitungen / Kabelbäume –  | fehlt | Erweiterung (Piping / Cabling) | nicht gefunden | AP-15 | 5 |
| G-01 | 26 Composites, Gitter, Generativ | Lattice – CAD-Gitter | fehlt | Erweiterung | Gitter nur als Slicer-Füllung (`slicer/config.rs`) | AP-15 | 5 |
| G-03 | 26 Composites, Gitter, Generativ | Composites – Lagen, Drapieren | fehlt | Erweiterung (Composite) | nicht gefunden | AP-15 | 5 |
| J-03 | 27 Import/Export | Formate – IGES, Parasolid, JT, ACIS, Fremd-CAD nativ | externe Voraussetzung | Basis / Interface-Erweiterungen | proprietäre SDKs | AP-15 | 5 |
| J-04 | 27 Import/Export | Import DataDoctor / ATB –  | fehlt | Basis | nicht vorhanden | AP-15 | 5 |
| Rn-01 | 28 Darstellung | Rendering – Raytracing, HDRI, Erscheinungsbilder | teilweise implementiert | Basis (Render Studio) | Decals/Mapping/Tiefenschärfe nicht gefunden | AP-15 | 5 |
| Pd-02 | 30 Qualität, PDM, ECAD | ModelCHECK – Prüfregeln, Batch | fehlt | Basis | nicht gefunden | AP-15 | 5 |

Prio 1 = Datenverlust/Fehlverhalten, 2 = gemeinsame Grundlage oder häufiges Modellierungsdetail,
3 = vollständiger Arbeitsablauf, 4 = Spezialfunktion, 5 = Erweiterung/separates Produkt
(noch keinem Paket zugeordnet). Paket = Arbeitspaket in
[CREO_IMPLEMENTATION_PLAN.md](CREO_IMPLEMENTATION_PLAN.md).

