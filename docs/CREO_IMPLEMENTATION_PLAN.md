# Creo Parametric 12 – Implementierungsplan für SolidWork

Grundlage: [CREO_FEATURE_MATRIX.md](CREO_FEATURE_MATRIX.md) (alle Zeilen) und
[CREO_GAPS.md](CREO_GAPS.md) (belegte Lücken). Stand 2026-12-20, Commit `7f44878` mit den
nicht eingecheckten Änderungen des Arbeitsbaums.

Das Audit ist **nicht vollständig**: Es deckt einen ersten Abschnitt ab (Abschnitt „Auditfortschritt“).
Daraus folgt keine Aussage über eine Creo-Parität und keine Prozentzahl.

## Reihenfolge und Abhängigkeiten

```
AP-1 Stabile Referenzen ──┬─► AP-3 Bezugselemente ──┬─► AP-5 Profil/Drehen Tiefen
        │                 │                         ├─► AP-8 Muster (Referenz-/Punktmuster)
        ▼                 │                         └─► AP-12 Zeichnungsansichten (Hilfsansicht)
AP-2 Genauigkeit/Heilung ─┴─► AP-6 Schale/Schräge ──► AP-7 Rundungsübergänge
AP-4 Parameter/Beziehungen ──► AP-8 Bemaßungsmuster, AP-14 Gruppen/UDF ──► Familientabellen
AP-9 Zug/Helix (braucht AP-4 für trajpar)
AP-10 Bohrungen/Gewinde (unabhängig)       AP-11 Skizzierer (unabhängig)
AP-13 Baugruppenbedingungen (braucht AP-1 für Komponentenreferenzen)
AP-15 Erweiterungsbereiche (Formenbau, CAM, Simulation, Rahmen, Rohr, Kabel, Composites)
```

## Arbeitspakete

Jedes Paket gilt erst als abgeschlossen mit: Datenmodell (serde-Default für alte Dateien),
Berechnung, Oberfläche, Persistenz, Undo/Redo (über `App::commit`, das `ModelData` als Ganzes
sichert), MCP-Werkzeug wo passend, Fehlermeldungen, Tests mit geometrischen Referenzwerten
(Änderung vorgeschalteter Maße, Speichern/Öffnen, Unterdrücken/Zurückholen, ungültige Eingaben)
und Eintrag in Matrix und Lückenliste.

| Paket | Inhalt (Matrix-IDs) | Abhängig von | Stand |
|---|---|---|---|
| **AP-1** Stabile Referenzen | Eigentümer an `FaceRef`/`EdgeRef`, Prüfung verwaister Referenzen, Eltern über Eigentümer (K-10, V-01, G-001) | – | **1a, 1b, 1c erledigt** (s. u.); offen: Erzeugerschlüssel für Rundungs-/Schalen-/Split-Flächen; 1d Werkzeug „Referenzen ersetzen“ (D-16) |
| **AP-2** Genauigkeit und Heilung | Teilgenauigkeit absolut/relativ im Modell, im Kern verwenden; Splitter/Kurzkanten entfernen (K-01, K-09) | – | offen; entspricht KERNEL_ROADMAP Stufe 4 |
| **AP-3** Bezugselemente | Ebenen: 3 Punkte, Mittel-/Winkelhalbierende, normal zu Achse, parallel durch Punkt (D-03, D-04, D-06) | AP-1 | **3a–3d erledigt** (s. u.); offen: Ebene normal zu Kurve, tangential durch Achse/Punkt; Punkt auf Fläche/Kurvenschnitt, Punkttabelle/-datei (Rest D-11, D-12); 3e: Kurve aus Gleichung/Datei (D-14); 3f: KS mit referenzierter Lage (D-15) |
| **AP-4** Parameter und Beziehungen | Parametertypen Real/Integer/String/Ja-Nein, Einheiten, IF/ELSE/ENDIF, Vergleiche, Stringfunktionen, Zykluserkennung; später Pro/PROGRAM (P-01…P-07) | – | **4a, 4b erledigt**: Logik, Typen, Textfunktionen, Zykluserkennung (s. u.); offen: Einheiten (P-02), eingeschränkte Parameter prüfen (P-03), Pro/PROGRAM (P-06) |
| **AP-5** Tiefenoptionen | „Durch bis“, Seite 2 mit allen Optionen, Drehen 2. Seite / bis ausgewählt (E-03, E-04, E-06) | AP-1 | **5a, 5b erledigt**: Seite 2, Endreferenz Punkt, Drehen Seite 2, „Durch bis“ eben/zylindrisch (s. u.); offen: „Durch bis“ an Freiform-/Kegelflächen und auf Seite 2, Drehen bis ausgewählt |
| **AP-6** Schale und Schräge | individuelle Flächendicken, ausgeschlossene Flächen, Dickenrichtung; Schräge mit getrennter Entformungsrichtung, geteilt, zwei Scharniere (H-02…H-07) | AP-1, AP-2 | **6a, 6b erledigt**: Einzeldicken, nach außen, ausgeschlossene Flächen je KE (s. u.); Rückfall für Ecken mit Topologieänderung (G-007, s. u.); offen: Eckoptionen der Teilschale, Schrägen-Ausbau |
| **AP-7** Rundungen | Zwischenradien, Übergänge Stop at Reference/Intersect/Patch/Blend, Auto Round (R-02, R-04, R-06) | AP-1, KERNEL Stufe 5 | offen |
| **AP-8** Muster | Bemaßungsmuster (Maßinkremente), Instanzen ausschließen, Referenz-/Punktmuster, Kreis-/Spiralgitter (M-02…M-05) | AP-4 | **8a–8d erledigt**: Instanzen auslassen, Bemaßungsmuster, Kreis-/Spiralgitter, Punkt- und Referenzmuster (s. u.); offen: Bemaßungsmuster in 2 Richtungen, Punkte aus KS/Datei, Auswahl im Grafikfenster |
| **AP-9** Zug und Helix | trajpar, mehrere Leitkurven, Orientierung, variable Steigung, Volumenhelix (Z-02, Z-03, Z-05, Z-06) | AP-4 | **9a erledigt**: variable Steigung (s. u.); offen: trajpar, mehrere Leitkurven, Orientierung, Volumenhelix |
| **AP-10** Bohrungen | UNF/Feingewinde/Rohrgewinde in der Bohrung, eigene Tabellen, Zeichnungsdarstellung kosmetischer Gewinde (B-04…B-06) | – | offen |
| **AP-11** Skizzierer | G2-Bedingung, Spline-Endbedingungen, Bogenlänge, Krümmungskamm, Text an Kurve (S-03, S-05, S-07, S-08) | – | offen |
| **AP-12** Zeichnungen | Hilfs-, gedrehte, Teil-, Halb-, unterbrochene Ansicht; Winkel-, Ordinaten-, Bogenlängenmaße; Wiederholbereiche (W-02, W-11, W-13) | AP-3 | offen |
| **AP-13** Baugruppen | tangential/zentriert/koplanar; vereinfachte Darstellungen; Shrinkwrap-Varianten; weitere Gelenke (A-02, A-11, A-13, C-02) | AP-1 | offen |
| **AP-14** Featuregruppen, UDF-Ausbau | Gruppen, lokale Gruppen, variable UDF-Maße (V-03, V-05) | AP-4 | offen |
| **AP-15** Erweiterungsbereiche | CAM-Verfahren, Formenbau-Schieber, Dynamik, Simulate-Analysearten, Rahmen, Rohr, Kabel, Composites, Lattice, ModelCHECK, IDD | AP-1…AP-6 | offen; vor Umsetzung je Bereich Audit vertiefen |

Externe Blockaden (nicht ersetzbar durch Nachbauten unter fremdem Namen): native Creo-/Fremd-CAD-
Formate, Parasolid, JT (proprietäre SDKs); Windchill-Anbindung (Serverprodukt); Creo Simulate- /
Ansys-Solver; GD&T-Advisor-Regelwerk (lizenzierte Normtexte ASME Y14.5 / ISO GPS).

## Abgeschlossene Etappen

### AP-1a – Eigentümer-verankerte Referenzen (2026-12-20)

* **Datenmodell**: `FaceRef::owner: Option<u64>`, `EdgeRef::owners: Option<[u64; 2]>`
  (`src/kernel/topology.rs`), serde-Default und `skip_serializing_if` → alte Dateien laden
  unverändert, neue Felder erscheinen nur, wenn gesetzt. Konstruktor `FaceRef::at` für
  Referenzen ohne Eigentümer.
* **Erfassung**: `Topology::owners` (Tag → Feature) wird von der Teilregeneration gesetzt
  (`Regen::owned_topo`, auch für die von `exact_snap` wiederverwendete Topologie);
  `face_ref`, `surface_ref`, `edge_ref`, `flex::face_ref` tragen den Eigentümer ein. Damit
  erhalten Auswahlen in der App und im MCP-Server den Eigentümer ohne weitere Änderungen.
* **Auflösung**: `Topology::match_ref` / `match_chain` bevorzugen Flächen bzw. Kanten des
  gespeicherten Eigentümers; sonst Lage und Normale wie bisher. Alle Aufrufer in Regeneration,
  App, MCP, Baugruppe, Schweißen, Simulation verwenden `match_ref`.
* **Fehlerbehandlung**: `Regen::missing_ref_owners` prüft vor jedem Feature die Eigentümer
  seiner gespeicherten Referenzen (über `regen::ref_owners`, das die serialisierte Form durchsucht
  und so jeden Featuretyp einschließlich Blech/Flex/Flächen abdeckt). Ist der Eigentümer gelöscht,
  unterdrückt, fehlgeschlagen oder zurückgesetzt, scheitert das Kind mit „Referenz fehlt … Referenz
  neu wählen oder das Eltern-KE zurückholen“. Ist der Eigentümer aktiv, hat aber keine Flächen
  (z. B. nach Umordnen), gilt die bisherige Lagezuordnung.
* **Eltern/Kind**: `App::feature_parents` nimmt den gespeicherten Eigentümer direkt; die
  8-%-Lageheuristik gilt nur noch für Referenzen ohne Eigentümer. „Unterdrücken mit Kindern“
  wird dadurch für neue Referenzen exakt.
* **Undo/Redo, Speichern**: Teil von `ModelData`, keine eigene Behandlung nötig; Round-Trip
  getestet.
* **Tests** `tests/reference_owners.rs` (7): Unterdrücken → „Referenz fehlt“, Zurückholen →
  wieder gültig; Löschen → „gelöscht“; Maßänderung vorgeschaltet → Kind folgt; verschobene
  Elternfläche wird über den Eigentümer statt über die nähere fremde Parallelfläche gefunden
  (Gegenprobe ohne Eigentümer zeigt das alte Fehlverhalten); Kantenreferenz einer Rundung;
  serde-Round-Trip und alte JSON-Formen; App-Eltern über Eigentümer bei großer Verschiebung.

### AP-1b – Verankerung alter Dateien beim Öffnen (2026-12-20)

* `regen::anchor_references(&ModelData) -> (ModelData, usize)`: eine Regeneration, vor jedem
  Feature werden seine eigentümerlosen `FaceRef`/`EdgeRef` (generisch über die serialisierte
  Form) auf der Topologie aufgelöst, auf der das Feature platziert wird, und der Eigentümer
  eingetragen. Die Geometrie bleibt gleich; idempotent.
* Aufruf beim Öffnen in der App (`App::read_part`, läuft im Lade-Thread) und im MCP-Server
  (`open_model`). Die Datei selbst wird erst beim nächsten Speichern geändert.
* Grenzen: unterdrückte Features und Features nach dem Einfügemarker werden nicht verankert
  (sie bekommen den Eigentümer beim nächsten Neudefinieren); Baugruppenreferenzen nicht.
* Kosten (`cargo run --release --example refbench`, Apple Silicon, Demo-Halter, 9 Features):
  Regeneration 13,84 ms ohne / 13,88 ms mit Eigentümerprüfung; Verankerung einmalig 11,2 ms.
  Große Modelle sind nicht gemessen.
* Tests: `old_files_get_their_owners_when_opened` (2 Referenzen verankert, Geometrie gleich,
  danach „Referenz fehlt“ beim Unterdrücken, idempotent), `opening_an_old_file_through_mcp_…`.

### AP-3a – Bezugsebenen-Definitionsarten (2026-12-20)

* **Datenmodell**: `PlaneKind::{Midplane, ThreePoints, NormalToAxis, ParallelThroughPoint}`,
  `DatumPlaneDef::reference2`, `points` (serde-Default); `PlaneKind::USER` mit Beschriftungen;
  `FeatureKind::references` meldet die neuen Eltern (Punkte, zweite Ebene).
* **Berechnung** (`model/regen.rs`): `regen::midplane` (parallel: Mitte, für beide Normalen-
  orientierungen; nicht parallel: Winkelhalbierende 1/2 über `flip`), drei Punkte mit
  Kollinearitätsprüfung (relativ zur Punktabstandsskala), normal zu Achse durch Punkt oder
  Achspunkt, parallel durch Punkt mit Umkehren. `Regen::datum_point` meldet unterdrückte,
  fehlgeschlagene und gelöschte Punkte.
* **Oberfläche**: Bezugsebenen-Dialog mit Auswahl der Art und den passenden Sammlern (zweite
  Ebene, Achse, Bezugspunkte); Auswahl-Weiterleitung in `App::route_pick` (Mittelebene springt
  nach der ersten Ebene zur zweiten; drei Punkte werden gesammelt).
* **Automatisierung**: MCP `add_datum_plane` mit `kind`, `reference2`, `axis`, `points`, `flip`;
  Zusammenfassung in `get_feature`/`list_features`.
* **Tests** `tests/datum_planes.rs` (9) mit exakten Ebenengleichungen, Folgen einer Tiefenänderung,
  Punktverschiebung, kollinearen/zu wenigen Punkten, unterdrücktem Punkt, symmetrischer
  Extrusion auf der Mittelebene, alten Dateien, MCP.
* **Nicht automatisiert geprüft**: die Dialogbedienung selbst (keine UI-Testinfrastruktur für
  diesen Dialog gefunden); daher in der Matrix als Einschränkung vermerkt.

### AP-3b–3d – Achsen, Punkte, tangentiale Ebene (2026-12-20)

* **Datenmodell**: `AxisKind::{TwoPoints, Edge, Surface}` mit `DatumAxisDef::{points, edge, face}`;
  `PointKind::{Offset, OnEdge, AxisPlane}`, `CoordType::{Cartesian, Cylindrical, Spherical}`,
  `DatumPointDef::{csys, coord, edge, ratio, by_length, from_end, axis, plane}`;
  `PlaneKind::Tangent` mit `DatumPlaneDef::face` – alles serde-Default, alte Dateien laden
  unverändert (Test). `references()` meldet Punkte, KS, Achse, Ebene als Eltern.
* **Berechnung**: `regen::chain_shape` erkennt gerade und kreisförmige Kanten an ihren
  Kettenpunkten (Toleranz relativ zur Größe); `regen::point_on_chain` wertet Gerade und
  Kreisbogen exakt aus (Bogenlänge aus dem Kreis, nicht aus der Sehnenpolylinie); `Regen::cylinder`
  nimmt die exakte Zylinderfläche des Tags, solange die Facettenpunkte darauf liegen, sonst die
  angepasste Achse; Achse/Ebene-Schnitt mit Parallelitätsprüfung.
* **Befund G-005** (beim Testen gefunden): gekrümmte Flächenreferenzen gingen nach einer
  Radiusänderung verloren (feste Toleranz in `match_surface`). Neu `Topology::match_surface_ref`
  (Eigentümer zuerst); eingesetzt bei kosmetischem Gewinde, Simulations-Randbedingungen und
  Baugruppen-Constraints auf Zylinderflächen. Der Gewindetest schlug vor der Korrektur fehl.
* **Oberfläche**: Achsen- und Punktdialog mit Auswahl der Art; Sammler für Punkte, Kante,
  Fläche, KS, Achse, Ebene; Weiterleitung in `App::route_pick`; Eltern in `minibar.rs`.
* **Tests** `tests/datum_axes_points.rs` (9).

### AP-6a – Schale: Einzeldicken, nach außen (2026-12-20)

* `ShellDef::other: Vec<ShellFaceThickness>` (ebene und gekrümmte Flächen), `ShellDef::outward`.
* Berechnung: `builders::move_planes` mit Dicke je Fläche; nach außen = versetzter Körper minus
  Original, an entfernten Flächen geöffnet.
* Dialog „Nicht-Standard-Dicke“ mit eigenem Auswahlziel `PickTarget::ShellOther` und Dicke je
  Eintrag; Schalter „Nach außen“; MCP `other_thickness`, `outward`.
* Tests `tests/shell_options.rs` (6) gegen exakte Quadervolumina. Toleranz relativ 1e-8: die
  BSP-Booleschen Operationen liefern 7·10⁻¹⁰ relative Abweichung (Gleitkomma, keine Facettierung).
  Beim Zylinder liegen Außenwandpunkte auf Facettensehnen (Sehnenhöhe < 0,05 mm), daher dort
  Bereichsprüfung statt Gleichheit.
* Offen: ausgeschlossene Flächen (Teilschale, H-03).

### AP-5a – Tiefenoptionen (2026-12-20)

* `Side2::{ToNext, ToSelected}`, `ExtrudeDef::{to_point, to_ref2, to_point2}`,
  `RevolveDef::angle2`. „Bis nächste“ in `Regen::to_next` ausgelagert und für beide Seiten genutzt;
  Seite 2 bis Ebene schneidet das Werkzeug an der Ebene (Seite der Skizzierebene bleibt);
  Endreferenz Bezugspunkt = Tiefe bis zur Ebene durch den Punkt parallel zur Skizzierebene.
* **Befund G-006**: `to_ref` und `HoleDef::depth_ref` fehlten in `references()` → behoben.
* Dialog: Seite 2 mit allen fünf Optionen und Sammler (`PickTarget::DepthRef2`), Endreferenz
  nimmt auch Bezugspunkte; Drehen „Seite 2“. MCP: `depth_type=to_selected` + `to` (vorher fehlte
  „bis ausgewählt“ im MCP ganz), `side2`, `depth2`, `to2`, `angle2`.
* Tests `tests/depth_options.rs` (6).
* Offen: „Durch bis“ bis zu gekrümmter Fläche (E-03), Drehen bis ausgewählt.

### AP-4a – Beziehungen mit Logik (2026-12-20)

* `expr.rs`: Vergleiche (== != <> ~= < <= > >=, Ergebnis 1/0), & | ! ~, keine verketteten
  Vergleiche, einzelnes `=` im Ausdruck mit Hinweis auf `==`; sinh/cosh/tanh, mod,
  floor/ceil/round mit Nachkommastellen.
* `evaluate_parameters`: IF … ELSE … ENDIF geschachtelt; ungenommene Zweige werden nicht
  ausgewertet; ELSE/ENDIF ohne IF und offene IF gemeldet; Zuweisung trennt am ersten `=`, das nicht
  Teil eines Vergleichs ist (`assignment_split`); Namen wie IFX/ELSEWHERE bleiben Zuweisungen.
* Tests `tests/relations_logic.rs` (4), u. a. IF schaltet eine Extrusionstiefe 10 ↔ 30.
* Offen: Parametertypen/Strings, Einheiten, Zyklen, Pro/PROGRAM.

### AP-8a – Musterinstanzen auslassen (2026-12-20)

* `PatternDef::excluded: Vec<[u32; 2]>` (Index Richtung 1/2, 1-basiert, Ausgangs-KE [1, 1]);
  einindizierte Muster zählen [2, 1], [3, 1] … in Erzeugungsreihenfolge.
* `RegenResult::pattern_instances` liefert alle Instanzen mit Status für die Liste im Dialog
  („Optionen ▸ Instanzen“, Häkchen je Instanz); MCP `add_pattern exclude`.
* Tests `tests/pattern_exclude.rs` (5): Lücken an den richtigen Stellen, Anzahl ändern,
  Achsen-/Tabellenmuster, Ausgangs-KE, Speichern/alte Dateien, MCP.
* Offen: Auswahl der Instanz im Grafikfenster.

### AP-1c – Erzeugerschlüssel für Flächen (2026-12-20)

* `TagAllocator::key` ordnet jeder Fläche aus Profil- und Drehkörpern einen stabilen Schlüssel zu
  (Skizzenelement bzw. Deckfläche Anfang/Ende, `key_entity`); `FaceRef::key`, `EdgeRef::keys`,
  `Topology::keys`. `match_ref` prüft Eigentümer + Schlüssel vor der Lage.
* Tests `tests/topological_naming.rs` (3): zwei Deckflächen desselben Mehrbereichsprofils mit
  gleicher Normale bleiben nach Maßänderung unterscheidbar (G-004 für diese Fälle behoben).

### AP-4b – Parametertypen, Textausdrücke, Zykluserkennung (2026-12-20)

* `Parameter::kind: ParamType {Real, Integer, String, YesNo}` (serde-Default Real, alte Dateien
  unverändert); `ModelData::evaluate_all` wertet in Abhängigkeitsreihenfolge aus
  (`expr::identifiers`), meldet Zyklen „A → B → A“ und davon abhängige Parameter.
* `expr::Val {Num, Str}`: Textliterale, Verkettung, Textvergleiche, ITOS, RTOS, STRING_LENGTH,
  SEARCH, EXTRACT, UPPER, LOWER; Beziehungen schreiben typgerecht; `RegenResult::strings`.
* Typ-Spalte im Parameterdialog; MCP `set_parameters types` (Zyklen werden abgelehnt).
* Tests `tests/parameter_types.rs` (6).

### AP-8b – Bemaßungsmuster (2026-12-20)

* `PatternKind::Dimension`, `PatternDef::dim_incs: Vec<DimIncrement {path, inc}>`; jede
  Instanz ist das Ausgangs-KE mit um k·Inkrement geänderten Maßen (`features::bump_field`),
  neu regeneriert; Auslassen wie AP-8a.
* Dialog „Bemaßung“ mit Maßauswahl aus den Feldern des Ausgangs-KEs; MCP
  `add_pattern kind=dimension, increments`.
* Tests `tests/dimension_pattern.rs` (4) mit exakten Volumina.

### AP-5b – „Durch bis“ (2026-12-20)

* `DepthType::ThroughUntil`, `ExtrudeDef::until_face`: ebene Zielfläche (Halbraum) oder
  Zylinder (von innen Schnitt, von außen Zylinder + „Schatten“-Halbraum abziehen).
* Auswahlziel `PickTarget::UntilFace`, Eltern-KE über `feature_parents`; MCP `through_until`.
* Tests in `tests/depth_options.rs` (3).

### AP-8c / AP-9a – Kreis-/Spiralgitter, variable Steigung (2026-12-20)

* `FillGrid::Circle`, `FillGrid::Spiral` (`FillGrid::points`, Spirale mit exakter
  Bogenlänge per Newton); MCP `add_pattern kind=fill, grid`. Tests `tests/fill_grids.rs` (3).
* `HelixDef::pitch_points`, `features::helix_angle` (2π ∫ da/p(a), je Abschnitt exakt);
  Dialog „Variable Steigung“. Tests in `tests/new_features.rs` (2).

### AP-6b – Teilschale, und Speicherfehler der Schale (2026-12-20)

* `ShellDef::excluded`: die materialhinzufügenden KEs der gewählten Flächen bleiben massiv; ihr
  Körper wird um die Wanddicke vergrößert von der Höhlung abgezogen, damit die Wand dahinter
  erhalten bleibt. Auswahlziel `PickTarget::ShellExclude`; MCP `add_shell exclude`.
* Beim Testen gefunden (G-007): Schale an einem bündig überstehenden Zapfen ließ den Speicher
  volllaufen. Behoben im BSP-Aufbau (Abbruch garantiert) und mit
  `builders::move_planes_checked` (verständliche Fehlermeldung mit Eckpunkt).
* Tests in `tests/shell_options.rs` (4, darunter der Regressionstest des Speicherfehlers).

### G-007 vollständig – Schale aus konvexen Wandstücken (2026-12-20)

* `builders::shell_walls(topo, thick, outward)`: Wandbereich als Vereinigung konvexer Stücke –
  Säule je Flächenpolygon, je Kante das Stück bis zum Schnittpunkt beider versetzter Ebenen
  (neben einer offenen Fläche bis zu deren Ebene), je Ecke die Hülle aus Ecke, Versatzpunkten
  und Zweier-/Dreier-Schnittpunkten. Hüllstücke werden geprüft (Volumen > 0, geschlossen, alle
  Punkte innen); fast gleiche Punkte werden zusammengelegt.
* Schale: scheitert `move_planes_checked`, gilt Teil ∩ Wand (innen) bzw. Wand − Teil (außen);
  `RegenResult::shell_fallback` nennt die betroffenen Schalen. Ausgeschlossene KEs werden im
  Rückfall über dieselben Stücke vergrößert.
* Schräge nutzt `move_planes_checked` und meldet eine Ecke, an der sich die geneigten Flächen
  nicht in einem Punkt treffen.
* Tests `tests/shell_walls.rs` (5): gleiche Volumina wie der Ebenenversatz an Quader, L-Profil
  (einspringende Kante), gefaster Kontur (stumpfe Kanten), geschlossener Schale, Einzeldicke,
  Zylinder und nach außen; Überstand mit Mindestwanddicke an jeder Höhlungsecke; Schräge
  5° exakt (Keil 20·20·tan 5°/2·30).

### AP-8d – Punkt- und Referenzmuster (2026-12-20)

* `PatternKind::Point`: eine Instanz je skizziertem Punkt (`SkKind::Point` in `sketch` auf
  `sketch_plane`) und je Bezugspunkt (`point_ids`, auf die Ebene projiziert); Bezugspunkt des
  Ausgangs-KEs ist die Mitte seines Werkzeugkörpers in der Musterebene, ein Punkt dort trägt das
  Ausgangs-KE selbst.
* `PatternKind::Reference`: folgt `ref_pattern` oder dem Muster, das ein Eltern-KE des
  Ausgangs-KEs mustert (`features::ref_owners`). Platzierungen aller Transformationsmuster stehen
  in `RegenResult::pattern_xforms` (nur gebaute Instanzen; Auslassen wirkt durch).
  Werkzeug-KEs werden kopiert; KEs ohne Werkzeugkörper (geprüft: kosmetisches Gewinde) je
  Instanz auf verschobenen Referenzen neu angewendet (`features::moved_refs`, Eigentümer der
  gemusterten KEs → gefolgtes Muster).
* Beim Testen gefunden und abgesichert: Eine verschobene Referenz ohne passende Geometrie (die
  gefolgte Instanz liegt neben dem Teil) wurde still an eine andere Kante gebunden bzw. schnitt
  nichts. Jetzt muss jede verschobene Referenz auf dem Teil liegen (`Regen::missing_moved_ref`),
  sonst Fehler mit Instanznummer.
* Dialog „Punkt“ (Ebene, Punkte skizzieren, Bezugspunkte) und „Referenz“ (Auswahl des Musters
  oder automatisch); MCP `add_pattern kind=point` (`plane`, `points`, `datum_points`) und
  `kind=reference` (`follow`).
* Tests `tests/point_reference_patterns.rs` (6).

### AP-9b – Zug mit variablem Querschnitt (2026-12-20)

* `SweepDef::trajectories`: zusätzliche Leitkurven, skizziert in der Ebene der Hauptleitkurve
  (alte Dateien ohne das Feld laden unverändert, gespeichert wird es nur wenn belegt).
* Verwendet eine Querschnittsbemaßung `TRAJPAR` oder `TRAJn_X/Y`, oder gibt es Zusatzleitkurven,
  wird der Querschnitt an jeder Station neu gelöst (`Regen::variable_sweep`): Stationen an den
  Ecken der Leitkurve und mindestens 48 entlang der Länge; `TRAJPAR` = Bogenlänge / Gesamtlänge;
  `TRAJn_X/Y` = Durchstoßpunkt der Leitkurve n durch die Querschnittsebene in
  Querschnittskoordinaten. Fehler: Zusatzleitkurve zu kurz, Querschnitt unlösbar, Querschnitt
  ändert seine Gestalt, trajpar im Volumenzug/Zug-Verbund.
* Dialog „Referenzen“: zusätzliche Leitkurven hinzufügen/editieren/entfernen; Modellbaum zeigt
  sie als Skizzen des KEs.
* Tests `tests/variable_sweep.rs` (6) mit exakten Keilstumpf-Volumina.

### AP-9c – Volumen-Spiralzug (2026-12-21)

* `HelixDef::volume` (nur gespeichert wenn gesetzt). Der Querschnitt braucht eine eigene
  Mittellinie; um sie gedreht ergibt er das Werkzeug, das entlang der Spirale geführt wird und
  sich dabei mit ihr um die Spiralachse dreht (auch bei variabler Steigung).
* Der überstrichene Bereich ist die Vereinigung der konvexen Hüllen des Werkzeugs in
  aufeinanderfolgenden Lagen (`builders::convex_sweep`): exakt für das Polyederwerkzeug bei
  reiner Verschiebung, sonst höchstens um die Pfeilhöhe der Sehnen daneben; Lagen so dicht, dass
  sie ≤ 1 % der Werkzeuggröße beträgt, mindestens 36 je Windung.
* Fehler: Mittellinie fehlt, mehr als eine Kontur oder Löcher, Querschnitt beidseits der Achse,
  Werkzeug nicht konvex (z. B. Ring).
* Dialog: Typ „Spiralzug“/„Volumen-Spiralzug“; der Querschnitt verlangt dann wie eine
  Rotation eine Mittellinie.
* Test mit beweisbaren Schranken statt geschätzter Toleranz: Kugelwerkzeug → Rohrformel
  π r² L + 4/3 π r³ mit Inkugel des Polyeders (unten) und Rohr r + Pfeilhöhe (oben).
* Offen: nicht konvexe Werkzeuge (Zerlegung), Neigung/Orientierung des Werkzeugs.

### AP-9d – Schnittebenensteuerung des Zugs (2026-12-21)

* `SweepDef::orient` (`Normal zu Leitkurve` = bisheriges Verhalten und Vorgabe, `Normal zu
  Projektion`, `Konstante Normalenrichtung`) mit `orient_dir` (Weltachse oder Bezugsachse);
  beide Felder werden nur gespeichert, wenn sie vom Vorgabewert abweichen.
* `regen::sweep_orient_axes` liefert die Schnittachsen je Leitkurvensegment,
  `builders::sweep_rings_framed` setzt die Querschnitte mit Gehrung an der Winkelhalbierenden
  benachbarter Schnittebenen (bei konstanter Normale ist das eine reine Verschiebung). Die
  Skizzierebene des Querschnitts (`RegenResult::sweep_section_plane`) und die Flächenenden
  folgen der Steuerung; der variable Querschnitt (AP-9b) ebenso.
* Fehler: Segment senkrecht zur konstanten Normale, Segment parallel zur Projektionsrichtung,
  Richtung fehlt, Steuerung bei Volumenzug/Zug-Verbund.
* Tests `tests/sweep_orientation.rs` (4) mit Cavalieri-Volumina, dazu trajpar mit konstanter
  Normale in `tests/variable_sweep.rs`.

### AP-9e – Ausrichtung des Zugquerschnitts (2026-12-21)

* `SweepDef::orient_plane`: Richtung der Schnittebenensteuerung als Normale einer Ebene.
* `SweepDef::x_traj` (X-Leitkurve): die x-Achse des Querschnitts zeigt an jeder Station zum
  Durchstoßpunkt der gewählten Zusatzleitkurve (`regen::rail_crossing`, `x_traj_frame`); die
  Skizzierebene des Querschnitts folgt. Fehler, wenn die X-Leitkurve durch die Hauptleitkurve
  läuft oder nicht bis zur Station reicht.
* Tests in `tests/sweep_orientation.rs` (jetzt 7).

### AP-4c – Einheiten an Parametern, &NAME in Notizen (2026-12-21)

* `Parameter::unit`: der Wert steht in seiner Einheit und wird in Modelleinheiten (Creos
  mmNs-System, Winkel in Grad) verwendet (`eng::units::to_model`); Formeln aus Parametern mit
  Einheit sind schon in Modelleinheiten. `expr::dimension` prüft Summen, Vergleiche,
  Zuweisungen, Parameterformeln und IF-Bedingungen; reine Zahlen passen sich in Summen an.
* Zeichnungsnotizen ersetzen `&NAME` durch Parameterwerte und Systemnamen
  (`drawing::expand_note`).
* Parametertabelle: Spalte „Einheit“; MCP `set_parameters units`.
* Tests `tests/parameter_units.rs` (5).

### AP-1d – Referenzen ersetzen (2026-12-21)

* `features::list_refs`, `replace_ref`, `RefItem`, `DatumClass`; `ModelData::replace_references`
  mit Typ- und Reihenfolgeprüfung (die neue Referenz muss von einem früheren KE stammen).
* Dialog „Referenzen ersetzen…“ im Kontextmenü des Modellbaums: die neue Referenz wird im
  Grafikfenster gewählt; nur dieses KE oder alle KEs; die Ersetzung wird nur übernommen, wenn
  die betroffenen KEs regenerieren (Rückgängig über den normalen Commit).
* MCP `list_references`, `replace_references`; Tests `tests/replace_references.rs` (6).

### AP-1e – Erzeugerschlüssel für Rundungs-, Fasen- und Schalenflächen (2026-12-21)

* `builders::KEY_ROUND`, `KEY_CHAMFER`, `KEY_SHELL`, `key_hash`, `TagAllocator::key_since`.
* Rundung/Fase: alle Tags eines Kantenwerkzeugs bekommen den Schlüssel aus Eigentümer und
  Schlüssel der beiden Flächen der Kante (`regen::edge_gen_key`), im Polygon- wie im exakten
  B-rep-Pfad.
* Schale: die versetzten Flächen bekommen eigene Tags der Schale, geschlüsselt nach ihrer
  Ausgangsfläche (`Regen::retag_offset`); eine Referenz auf eine Innenwand meldet bei
  unterdrückter Schale einen Fehler statt an eine Außenfläche zu binden.
* `Topology::match_surface_ref` bevorzugt gekrümmte Flächen mit dem gespeicherten Schlüssel.
* Tests `tests/generator_keys_round_shell.rs` (3).

### AP-R6 – Feine Rundungen (2026-12-21)

* `RoundDef::fine`: Rundungsbogen mit 48 Facetten; Gehrung, wo sich genau zwei Ketten eines
  Satzes treffen (`builders::clip_halfspace`), Werkzeuge eines Satzes vereint abgezogen.
* Dashboard „Qualität ▸ Feine Rundungen“, Optionen, MCP `add_round fine`.
* Werkzeuge einzeln lokal abgezogen (Laufzeit an großen Importteilen), auch mit „Flächen verlängern“.
* Tests `tests/fine_rounds.rs` (6): exaktes Volumen am Sechskantloch (Pappus mit Gehrung), mit und ohne Flächen verlängern, geschlossener Körper.

### AP-E7 – Drehen ohne Ärger (2026-12-21)

* `RevolveDef::axis` (externe Drehachse), `thin`/`thickness` mit Beschnitt an der Achse,
  offener Halbschnitt wird an der Achse geschlossen, relative Toleranz, klarere Meldungen.
* Registerkarte: Achswahl im Modell oder aus der Liste, „Dünn“; Optionen; Sketcher-Hinweise.
* Nachtrag: Kante als Achse (`axis_edge`), Bis ausgewählt für beide Seiten, Dünn einseitig,
  Polylinien als eine Wand mit Gehrung.
* MCP `add_revolve axis/axis_edge/to/to2/thin/thickness/thin_side`; Tests `tests/revolve_smooth.rs` (21).

## Teststand

`cargo test --no-fail-fast` am 2026-12-20 nach AP-1a–1c/3a–3d/4a–4b/5a–5b/6a–6b/8a–8c/9a, unter
einem Speicherwächter (4 GB): **1021 bestanden, 0 fehlgeschlagen, 1 ignoriert** (vorbestehend;
106 Testbinärdateien; Stand nach Drehen ohne Ärger, vollständiger Lauf unter dem Speicherwächter). Neu: `tests/reference_owners.rs` (9), `tests/datum_planes.rs` (9),
`tests/datum_axes_points.rs` (9), `tests/shell_options.rs` (10), `tests/depth_options.rs` (9),
`tests/relations_logic.rs` (4), `tests/pattern_exclude.rs` (5), `tests/topological_naming.rs` (3),
`tests/parameter_types.rs` (6), `tests/dimension_pattern.rs` (4), `tests/fill_grids.rs` (3),
`tests/shell_walls.rs` (5), `tests/point_reference_patterns.rs` (6), `tests/variable_sweep.rs` (6), `tests/volume_helix.rs` (5), `tests/sweep_orientation.rs` (7), `tests/parameter_units.rs` (5), `tests/replace_references.rs` (6), `tests/generator_keys_round_shell.rs` (3),
dazu 2 Tests in `tests/new_features.rs`.
Nicht automatisiert geprüft: die Bedienung der neuen Dialogteile (keine UI-Testinfrastruktur für
das Feature-Dashboard gefunden).

## Auditfortschritt je Funktionsbereich

„Untersucht“ = Datenmodell und Regenerierungspfad gelesen, Creo-Quelle zugeordnet.
„Nicht untersucht“ = in diesem Abschnitt nicht oder nur per Schlüsselwortsuche betrachtet.

| Bereich | Untersucht | Noch nicht untersucht | Belegte Unterschiede | Umgesetzt |
|---|---|---|---|---|
| 1 Geometriekern | Genauigkeit, Einheiten, exakte Flächen, Quilts, Körper, Referenzidentität | Periodische Flächen/Nähte, Selbstdurchdringung, Toleranzfortpflanzung im Detail | K-01, K-02, K-09, K-10 (teilw.) | AP-1a |
| 2 Bezugselemente | Ebenen, Achsen, Punkte, Kurven, KS (Datenmodell + Regeneration) | Intent-Referenzen, eingebettete Bezüge | D-03…D-06, D-09, D-10 geschlossen; D-05, D-11, D-12 teilweise; D-14, D-15 offen | AP-3a–3d |
| 3 Skizzierer | Elementarten, Bedingungsarten, Maßstatus | Erzeugungsvarianten je Werkzeug, Solver-Alternativen, Ziehverhalten, Import/Bereinigung, Palette | S-03, S-05, S-07, S-08 | – |
| 4 Parameter/Beziehungen | Parameterstruktur, Beziehungsauswertung, Funktionsumfang | Zugriffsrechte, Komponentenparameter, Übergabe zwischen Modellen | P-01, P-02, P-05 (teilw.), P-06, P-07 | AP-4a |
| 5 Extrusion/Drehung/Rippe | Datenmodell, Tiefenoptionen | Mehrkörper-Verhalten je Option, offene Profile bei Volumen | E-03; E-04, E-06 teilweise | AP-5a |
| 6 Zug/Verbund/Helix | Datenmodell | Verbund-Optionen (Anschlussbedingungen, Querschnittszuordnung) | Z-02, Z-03, Z-05, Z-06 | – |
| 7 Rundung/Fase | Datenmodell (Sätze, Querschnitte, Übergänge) | Ausführungspfad je Querschnitt, Verhalten an kleinen Radien, Fasenübergänge | R-02, R-04, R-06 | – |
| 8 Schale/Versatz/Schräge | Datenmodell Schale/Schräge | Versatzarten (`SurfOp`), Richtung bei Schale | H-03, H-05…H-07 (H-02, H-04 geschlossen) | AP-6a |
| 9 Bohrung/Gewinde | Datenmodell, Platzierung | Zeichnungsdarstellung, Gewindeauslauf | B-04…B-06 | – |
| 10 Muster | Datenmodell | Gruppenmuster, Muster von Mustern, Auflösen, Körpermuster | M-02, M-03, M-05 (M-04 geschlossen) | AP-8a |
| 11 Flächen | Liste `SurfOp` | jede Unteroperation einzeln | F-02 | – |
| 12 Style/Freestyle/Warp | Style-Höhenfeld, Warp-Suche | Freestyle-Ausführung | Y-01, Y-03 | – |
| 13 Featureverwaltung | Unterdrücken, Familientabelle (Struktur) | Umordnen, Einfügemodus, UDF-Details, Regenerierungssteuerung | V-01 (teilw.), V-05 | AP-1a (Teil) |
| 14 Baugruppen | Bedingungsarten | Unterbaugruppen, Austausch, flexible Komponenten, Explosionszustände | A-02 | – |
| 15 Top-Down | Schlüsselwortsuche | Skeleton, Copy/Publish Geometry, selektives Laden | A-11, A-13 | – |
| 16 Blech | Operationsliste, Freistiche | Eckbehandlung, Werkzeugformen im Detail | L-02…L-04 | – |
| 17 Zeichnungsansichten | Ansichtsarten im Datenmodell | Schnittarten, Schraffur, Ansichtsabhängigkeiten | W-02 | – |
| 18 Zeichnungsdetails | Maßarten, Toleranzarten | Symbole, Formate, Revisionsdaten | W-11, W-13 | – |
| 19 MBD | Annotation-Datenmodell | semantische Referenzen, Validierung | T-03 | – |
| 20 Analyse | Messen, Masse, Spiel | gespeicherte Analysen, Reflexion | N-02, N-03 | – |
| 21 Mechanismus | Gelenkarten | Motorprofile, Messgrößen im Detail | C-02, C-04 | – |
| 22 Simulation | Studienarten, Randbedingungen | Netzsteuerung, Ergebnisabfragen | Q-01, Q-02 | – |
| 23 CAM | Operationsarten, Maschinenarten | Werkzeugdefinition, Simulation, Ausgabe | X-02 | – |
| 24 Formenbau | README-Umfang | Ausführungspfad | O-02 | – |
| 25 Rahmen/Rohr/Kabel | Schlüsselwortsuche | – | I-01, I-02 | – |
| 26 Composites/Gitter/Generativ | Schlüsselwortsuche | Topologieoptimierung (`apps/topopt.rs`) | G-01, G-03 | – |
| 27 Import/Export | Formatliste (Doku), Tests | Struktur/Farben/Namen je Format | J-03, J-04 | – |
| 28 Darstellung | Schlüsselwortsuche | Ansichtsverwaltung, Schnitte, Erscheinungsbilder | Rn-01 | – |
| 29 Bedienung/Automatisierung | API, CLI | Mapkeys, Trail, Suchwerkzeug, Konfiguration | – | – |
| 30 Qualität/PDM/ECAD | PDM, ModelCHECK-Suche | IDX, Cross-Highlighting | Pd-02 | – |

## Nächste Schritte

1. AP-9: Steuerung „Normal zu Fläche“, Richtung aus Kante;
   räumliche Leitkurven (Zusatzleitkurven außerhalb der Hauptleitkurvenebene); nicht konvexe
   Werkzeuge und Werkzeugneigung beim Volumen-Spiralzug.
2. AP-4: Einheitenprüfung an KE-Bemaßungen; weitere Systemnamen in Notizen.
3. AP-1f: Schlüssel für Formschrägen-, Zug-/Verbund- und Split-Flächen; alte Referenzen auf
   Schaleninnenflächen beim Öffnen umschreiben; Referenzen ersetzen auch für Bezugspunktlisten
   und Skizzenreferenzen.
4. Audit vertiefen: Bereiche 3, 7, 11, 13, 14 (Ausführungspfade einzeln nachverfolgen) und die
   „URL nicht verifiziert“-Quellen durch gelesene r12-Seiten ersetzen.
