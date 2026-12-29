# The `.shapeit` file format

Schema 1 · ShapeIt 1.0 · This specification is under the Apache License 2.0,
like the rest of the repository: any program may read and write the format.

A `.shapeit` file keeps **how a model is made**, not the model itself: a list
of steps (make a box, cut it with a cylinder, move it…). ShapeIt rebuilds the
bodies from the steps every time it opens the file. Geometry is never the
truth in the file.

## Container

A ZIP archive (deflate or stored). Names are UTF-8.

| Entry | Required | What |
|---|---|---|
| `manifest.json` | yes | What the file is and which schema it uses |
| `cache.bin` | no | Built bodies, see below |
| `document.json` | yes | The steps and everything about the document |

Entries ShapeIt does not know are ignored when reading and not written back.
Later schemas may add a geometry cache and a thumbnail as further entries;
a reader must not depend on them.

ShapeIt writes the entries in this order, with no timestamps, so the same
document always gives the same bytes.

Limits: each entry at most 256 MiB uncompressed.

## Linked copies

A `copy` step with `"linked": true` (absent: false) keeps the shape of its
`body`: a later step that changes that shape changes the copy too, while
moves, turns, scaling and mates of either leave the other where it is. A step
that changes the shape of the copy itself ends the link. Nothing else is
stored: the link follows from the steps.

## Fixed bodies

A `fixed` step holds a body as it was built: `data` is the base64 of the body
(exact bodies as their surfaces, faceted ones as their triangles). It stands
in place of the steps that built the body and keeps the body's number.

## `cache.bin` (optional)

What was built, so that the file opens without building it again. It is only a
cache: a reader may ignore it, and ShapeIt does when the version, the code that
makes shapes (`application` holds a print of it) or the steps do not match. It holds the bodies at the end of the history and at the point the
quick-history limit back, each different body once.

Layout: `SIC1`, then parts, each a little-endian `u32` length and its bytes. The
first part is JSON (`version`, `application`, `points`, `steps`); the rest are
bodies: a tag byte `1` (exact, the kernel's compressed solid as JSON) or `2`
(mesh: counts, points as `f64`, triangles and their face as `u32`).

## `manifest.json`

```json
{
  "format": "shapeit",
  "schema": 1,
  "application": "ShapeIt 1.0.0"
}
```

| Field | Type | Meaning |
|---|---|---|
| `format` | string | Always `"shapeit"`; anything else is not a ShapeIt file |
| `schema` | integer ≥ 1 | The schema of `document.json` |
| `application` | string, optional | The program that wrote the file, for problem reports |

## `document.json`, schema 1

```json
{
  "steps": [
    { "id": 1, "operation": { "op": "primitive",
        "primitive": { "kind": "box", "size": [60, 40, 8] }, "at": [0, 0, 0] } },
    { "id": 2, "operation": { "op": "primitive",
        "primitive": { "kind": "cylinder", "radius": 5, "height": 20 }, "at": [30, 20, -5] } },
    { "id": 3, "operation": { "op": "boolean",
        "operation": "difference", "target": 1, "tools": [2], "keep_tools": false } }
  ],
  "looks": { "1": { "name": "Плита", "folder": "Детали" } },
  "selections": { "крепёж": [ { "kind": "body", "body": 1 } ] },
  "next_id": 4
}
```

Units: millimetres and degrees. Numbers are JSON numbers; ShapeIt writes
them so they read back to the same `f64`.

### Steps

| Field | Type | Meaning |
|---|---|---|
| `id` | integer, 1 ≤ id < 2⁵³ | Unique in the document; never reused |
| `operation` | object | What the step does (below) |
| `suppressed` | boolean, optional | Skipped when rebuilding; default false |
| `source` | object, optional | `{ "command": "model.box", "args": { … } }`: the command the step came from, when some of its numbers are expressions of variables. After any change of a variable, and on reading the file, the command runs again on those arguments and its result replaces `operation`. If it fails (a variable gone), the step fails with the reason and the stored `operation` is kept |

### Rollback

`"rollback": <step id>`, optional: the history is rolled back to just after
that step. Later steps are kept but not built; a new step is inserted after
the marker and becomes the marker. Absent: every step is built.

### Design table

`"table": { "columns": ["size", "wall"], "rows": [ { "name": "small", "values": ["10", "2"] }, … ], "active": 0 }`,
optional. Configurations: each row gives values (expressions, decimal
point) to the variables named by `columns`; an empty value leaves the
variable as it is. `active` is the row applied last. In CSV and XLSX the
first row is the header, its first cell heads the names of the rows.

### Variants

`"variants": [ { "id": 1, "name": "A", "steps": [ … ], "rollback": 3 }, … ]` and
`"variant": 2`, both optional. Design variants: `steps` of the variant in
use are what they were when it was entered (the live steps are the
document's `steps`); variants share the run of equal step ids at their
start. A variant made from step N copies the steps after N with new ids,
references remapped. Variables, requirements and versions belong to the
document.

### Versions

`"versions": [ { "id": 1, "name": "one box", "created": 1797938750, "snapshot": { …the document without its versions… } }, … ]`,
optional. Named snapshots. Going back to one keeps the current state as a
new version first; step ids stay unique across all versions.

### Requirements

`"requirements": [ { "id": 1, "kind": "fits_bed", "x": "220", "y": "220", "z": "250", "note": "printer" }, … ]`,
optional. `kind` is `volume_max` / `volume_min` (`limit` cm³, optional
`body`), `size_max` (`axis` x|y|z, `limit` mm, optional `body`), `fits_bed`
(`x`, `y`, `z` mm; X and Y may swap), `bodies_max` (`limit`),
`print_cost_max` (`limit`, `price` per kg), `print_time_max` (`limit`,
minutes), `colours_max` (`limit` extruders) or `no_collision`. The print
rules count the shown parts with the default profile in PLA. Limits are text: numbers or expressions of variables. They
are checked after each rebuild and never change the model.

### Variables

`"variables": [ { "name": "wall", "expression": "2", "comment": "…" }, … ]`,
optional, in order. A name starts with a letter, then letters, digits and `_`;
not a function or constant of the expression language and not an id such as
`b1`. An expression may use the variables above it only. Lengths are in mm,
angles in degrees.

Steps run in the order of the array. **A body is known by the id of the step
that made it**: the box above is body 1 for every later step, and stays body 1
after a boolean changes it. A step that refers to a body that does not exist
at that point fails; the file is still valid and the step is shown as failed.

### Operations

`op` names the kind.

| `op` | Fields | Effect |
|---|---|---|
| `primitive` | `primitive`, `at: [x, y, z]` | Makes a new body; `at` moves it |
| `boolean` | `operation`: `union` \| `difference` \| `intersection`; `target`: body; `tools`: bodies; `keep_tools`: boolean, default false | Changes `target`; the tools are used up unless kept |
| `move` | `bodies`, `offset: [x, y, z]` | Moves bodies |
| `rotate` | `bodies`, `about: [x, y, z]`, `axis: [x, y, z]`, `degrees` | Turns bodies about the line through `about` along `axis`, right-hand rule |
| `delete` | `bodies` | Removes bodies |
| `sketch` | `sketch`: plane, points, curves, constraints, dimensions | A sketch on a plane; makes no body. Edited in place: the whole sketch is one step |
| `space_sketch` | `sketch`: points, curves, constraints, dimensions in space | A sketch in space; makes no body |
| `extrude` | `sketch`: step; `regions`: `[[x, y], …]`, a point inside each region in sketch coordinates, empty or absent for all; `extent` (below); `combine`: `auto` \| `new` \| `join` \| `cut` \| `intersect`, default `auto`; `target`: body, absent for none | Pulls the regions along the sketch's normal. With a target it changes the target (`auto`: joins when pulled out, cuts when pushed in); otherwise it makes a new body |
| `revolve` | `sketch`, `regions`, `combine`, `target` as `extrude`; `axis`: `{ "kind": "x" }`, `{ "kind": "y" }` or `{ "kind": "line", "line": "c3" }`; `degrees` | Turns the regions about the axis, counter-clockwise looking against it; 360 closes the ring |

| `fillet` | `body`; `edges`: `[[x, y, z], …]`, a point on each edge (the nearest edge within 1 % of the body's size); `radius`; `chamfer`: `true` for a bevel, absent for a round | Rounds or bevels the edges; for a chamfer `radius` is the setback along each face. Changes the body |
| `shell` | `body`; `thickness`; `open`: points on the faces to remove (absent: a closed hollow) | Hollows the body inward; the result is a mesh. Changes the body |
| `push_pull` | `body`; `at`: a point on a flat face; `distance`: positive pulls out, negative pushes in | Sweeps the face along its normal and joins the slab to the body or cuts it out. Changes the body |
| `offset_faces` | `body`; `faces`: a point on each face; `distance` | Each face along its outward normal: a flat one as `push_pull`, a round one keeps its axis and changes its radius. Changes the body |
| `delete_faces` | `body`; `faces`: a point on the wall of each round hole | Fills each hole for the height of its wall. Changes the body |
| `move_element` | `body`; `element`: `face`, `edge` or `vertex`; `at`: a point on it; `by`: the move | Moves it by itself and what touches it follows. A flat face moved along its normal stays exact, as `push_pull`; anything else makes the body a mesh. Changes the body |
| `draft` | `body`; `faces`; `degrees` (0–45); `pull` (unit, default +Z); `top` (default false) | Each flat face standing along `pull` leans in by `degrees` about its lowest edge (highest with `top`). Changes the body |
| `hole` | `body`; `at`: a point on a flat face; `hole`: `diameter`, `depth` (absent: through), `flat` (a blind hole without the 118° drill point), `head`: `{ "kind": "counterbore", "diameter", "depth" }` or `{ "kind": "countersink", "diameter", "angle" }` | Drills square into the face with its axis through `at`. Changes the body |
| `sweep` | `sketch`, `regions`, `path` (a sketch on a plane or in space whose lines, arcs and curves make one open chain), `combine`, `target` | Carries each region along the path, mitred at corners. A new body, or joined to / cut from `target` |
| `loft` | `sketch`, `regions`, `sections` (sketches on planes, one closed loop each), `combine`, `target` | Joins the region through the sections in order with ruled faces |
| `scale` | `bodies`; `about`: a point; `factor` above zero; `axes`: three flags, left out when all | Makes the bodies that many times larger about the point, along those axes |
| `copy` | `body`; `offset` | A copy of the body moved by the offset: a new body |
| `split` | `body`; `origin`, `normal` of the plane | The body keeps the side the normal points to; the other side becomes a new body |
| `plane` | `plane` (`origin`, `x_axis`, `y_axis`, `source`) | A construction plane; no body. Its id in commands is `d<n>`. With `source` `{ "kind": "face", "face": "b1.f3", "offset": 5 }` it keeps `offset` above that face when the model changes, and so do the sketches on it |
| `axis` | `origin`, `direction` (unit) | A construction axis; no body. A `delete` naming a plane or axis hides it |
| `mirror` | `body`; `origin`, `normal` of the plane; `separate`: `true` for a new body | Joins the reflection to the body, or makes it a body of its own |
| `pattern` | `body`; `pattern`: `{kind: linear, direction, count, spacing}` or `{kind: circular, origin, axis, count, degrees}` | Joins `count` copies (the body included) into the body; round a full turn they are spaced 360 / count |
| `part` | `part`: a standard part's id (`bolt_hex`, `spur_gear`, …); `params`: its sizes and loads by name; `at` | A new body from the part library of this version; an unknown id or size makes the step fail |
| `frame` | `sketch`: a `space_sketch` step; `section`: a profile such as `al_2020`, `tube_sq_40x2`; `rotation`: degrees, absent for 0 | A new body: a bar along each line of the sketch, mitred where two meet, cut square where three or more meet |
| `script` | `name`; `code`: a Rhai script; `params`: `{name: value}`; `declared`: the parameters the script asks for, `{name, default, min, max}`; `api`: the version of the functions it calls, now 1 | A new body: every shown body the script makes in an empty document, joined. A script for a newer `api` fails with a note to update ShapeIt |
| `blank` | `name`; `source`: a whole `document.json` with `blank` set; `params`: `{variable: value}`; `at` | A new body: `source` with its variables set to `params`, every shown body joined, moved by `at`. The copy makes the file open without the user's blank |
| `import` | `name`; `data`: `{kind: "step", text}` — a STEP file of one body — or `{kind: "mesh", points, triangles, faces}` — base64 of little-endian `f32` x, y, z per point, `u32` three corners per triangle, `u32` the recognised face of each triangle | A new body from a file, carried in the document so it opens without that file |
| `process` | `body`; `process`: `lattice` with `pattern` (`gyroid`, `schwarz_p`, `honeycomb`, `struts`), `cell`, `thickness`, `shell`, `step` (sampling), or `relief` with `at` (a point on the face), `depth`, `detail`, `picture` `{width, height, data}` — base64 of one grey byte per pixel, at most 512 a side | `body` replaced by a mesh made from it |
| `scan` | `name`; `points`: base64 of little-endian `f32` x, y, z, at most 2 000 000 points | A cloud of points from a scan to fit planes and axes to; no body |
| `enclosure` | `board`: `{min, max, thickness, holes: [[[x, y], d], …], openings: [{edge: 0–3 (−x, +x, −y, +y), from, to, bottom}]}`; `params`: `{wall, floor, clearance, standoff, above, lid, port, fit}`; `lid`: `true` for the lid | A new body: the base of a box round the board's rectangle, with standoffs and openings, or its lid |
| `sheet_base` | `sketch`, `regions` (empty: all; one region), `gauge`: `{thickness, radius, k_factor}`, `material` (optional) | A new sheet metal body: the base wall on the side of the sketch's normal |
| `flange` | `body`, `at` (a point on the edge), `flange`: `{angle (deg, 180 = hem), length, radius (optional), inset, down}` | A flange on the sheet edge nearest `at` |
| `fold` | `body`, `from`, `to`, `degrees`, `radius` (optional), `flip` | The wall the line lies on folded along it |
| `sheet_cut` | `body`, `sketch`, `regions` | Regions of a sketch on a wall cut through it, square to the wall |

`extent`, by `kind`: `distance` with `distance` (negative: against the
normal); `symmetric` with `distance` (half each way); `two_sides` with
`forward` and `backward`.

Primitives, by `kind`:

| `kind` | Fields | Placed |
|---|---|---|
| `box` | `size: [x, y, z]` | From the origin to `size` |
| `cylinder` | `radius`, `height` | Axis along z, base at z = 0 |
| `cone` | `radius`, `height` | Base radius at z = 0, tip at z = height |
| `sphere` | `radius` | Centre at the origin |
| `torus` | `major`, `minor` (`minor` < `major`) | Around z, in the xy plane |

Sizes are at least 0.001 mm and at most 1 000 000 mm (1 km). Positions and
bodies after a move or a turn stay within 1 km of the origin on every axis.
Outside these limits the step fails; the file stays valid.

### `blank`

Set in a blank of the user (plan Д-4): `name`, `description` and `params`,
a list of `{variable, kind: length | angle | number, min, max}` naming
the variables that can be set where the blank is put. Absent in other
documents.

### Looks

`looks` maps a body id (as a string key) to how it is shown. They are not
steps: hiding a body is not part of its history.

| Field | Type | Default |
|---|---|---|
| `name` | string | `""`: "Body N" |
| `hidden` | boolean | false |
| `folder` | string | `""`: none |
| `parent` | body id | absent: none. The body this one goes along with when that is moved, turned, scaled or mated; the steps name every body they moved |
| `material` | string | `""`: the default material. Built-in ids are fixed ("aluminium"); a person's own start with "user:" |
| `colour` | `[r, g, b]`, sRGB bytes | absent: the material's own |
| `copy` | number | absent: not a copy. The number in the name of a copy, “Body (3)”: given once, so deleting another copy does not renumber it |
| `extruder` | 0–16 | 0: the first |
| `print` | `part`, `modifier`, `support_blocker`, `support_enforcer` | `part`: the others are told to the slicer and not printed |

### `materials`

Copies of the person's own materials the bodies use, so the file shows the
same on another computer: `id`, `name`, `group`, `look`, `density` (g/cm³),
`price` (per kg, absent: unknown), `engineering` (the material of the
calculations it stands for). Built-in materials are not copied.

### `scene`

How the realistic view lights the model; not a step of the history.

| Field | Type | Default |
|---|---|---|
| `environment` | string | `"studio"`; also "outdoor", "workshop", "showroom" or "user:name" (an HDR file of the person) |
| `exposure` | number, stops | 0 |
| `rotation` | number, degrees about the vertical | 0 |

### Selection sets

`selections` maps a name to a list of references:
`{ "kind": "body", "body": 1 }` or `{ "kind": "face", "body": 1, "face": 0 }`.
Face numbers follow the faces of the rebuilt body and can change when its
steps change.

### `drawing`

Optional: how the model is drawn. The views themselves are not stored; they are made from the model every time.

```json
"drawing": {
  "format": "A3", "scale": null, "views": ["front", "top", "left", "isometric"],
  "hidden": true, "section": false, "dimensions": true,
  "title": {"name": "", "designation": "", "material": "", "author": "",
            "checker": "", "organisation": "", "date": ""},
  "requirements": [], "notes": [{"at": [0, 0, 10], "text": "Ra 3,2"}],
  "standard": "eskd", "flat_pattern": false,
  "dims": [{"view": "front", "a": [0, 0, 0], "b": [40, 0, 0], "offset": 10, "tolerance": "H7"}],
  "marks": [{"view": "front", "at": [10, 0, 10], "kind": "thread", "size": "M6"}],
  "details": [{"view": "front", "at": [40, 0, 10], "radius": 4, "scale": 5}]
}
```

`format` is `A4`, `A3`, `A2`, `A1` or `A0`; `scale` is a number (2 is 2:1) or `null` to fit; `at`, `a` and `b` are points of the model in millimetres. `standard` is `eskd`,
`iso` or `asme`. A mark's `kind` is `text` (`text`), `thread` (`size`), `weld`
(`leg`, `around`), `roughness` (`ra`), `datum` (`letter`) or `tolerance`
(`form`: `flatness`, `roundness`, `parallelism`, `perpendicularity` or
`position`; `value`; `datum`).

### `units`

The units sizes are shown in: `"mm"` (the default, left out), `"cm"`, `"m"`
or `"in"`. Every length in the file is in millimetres whatever this says.

### `pins`

Sizes pinned to the model (left out when there are none). Each is
`{ "parts": [ ... ] }` with one part (its size) or two (the gap between
them). A part is `{ "body": 1, "kind": "edge", "at": [x, y, z] }`, `kind`
being `face`, `edge` or `vertex`: after a rebuild the part of that kind of
the body nearest to `at` is the one measured. Pins are not steps of the
history.

### `next_id`

The id the next step will get. A reader sets it past the largest step id if
it is smaller.

## Identifiers outside the file

ShapeIt's command line, MCP server and chat write bodies as `b<id>`, faces
as `b<id>.f<face>`, steps as `s<id>`. They are not stored in the file.

## Reading rules

A reader must refuse a file, with the reason, when:

- it is not a ZIP archive, or has no `manifest.json`, or `format` is not
  `"shapeit"` — *not a ShapeIt file*;
- `document.json` is missing or is not valid JSON of the schema, a step id is
  0, 2⁵³ or more, or used twice, or `schema` is 0 — *damaged*.

A step that cannot be built (a size of 0, a body that is not there, a boolean
with nothing in common) does not make the file damaged: it is shown as a
failed step with its reason.

## Schemas and migrations

`schema` is raised whenever the meaning of `document.json` changes. ShapeIt
opens older schemas by migrating them one schema at a time (1 → 2 → …); each
migration is tested with a file of the old schema in
[`tests/corpus/shapeit/`](../tests/corpus/shapeit). Before 1.0 the schema may
change freely; from 1.1 on every release opens files of all earlier schemas.

A file of a **newer** schema is opened to view only. ShapeIt reads what it
understands, ignores fields it does not know, says which version wrote the
file and offers to check for updates. It never writes over such a file. If a
step is of a kind it does not know, the file cannot be shown.

## Writing rules

- Write to a temporary file in the same folder, then rename it over the old
  one, so a crash never leaves half a file.
- Keep the previous file as `<name>.shapeit.bak`.
- While a ShapeIt edits a file it holds `.~<name>.shapeit.lock` next to it;
  another copy of ShapeIt then opens the file read-only.

## Examples

- [`tests/corpus/shapeit/`](../tests/corpus/shapeit): valid files (`ok-*`),
  a newer one (`newer-*`) and damaged ones (`bad-*`), each with the outcome
  its test expects.
- [`assets/examples/`](../assets/examples): the example parts of the start
  screen.

## Шаги сборки

`mate`: `bodies` — тела, которые переносятся; `mates` — список `{kind, at, to, to_at, value, flip}`: `at` — точка на грани первого переносимого тела, `to` — шаг тела-опоры, `to_at` — точка на его грани.

`route`: `points` (мм), `diameter`, `wall` (0 — сплошное), `bend` (радиус гиба, 0 — острый угол).

Шаги здания (фаза 14), размеры в мм, Z вверх:

- `wall`: `from`, `to` (оси стены, `from[2]` — отметка этажа), `height`, `thickness`.
- `opening`: `wall` — шаг стены, `door` (дверь или окно), `offset` от начала стены, `width`, `height`, `sill`. Тело этого шага — полотно или стекло, из тела стены вырезается проём.
- `slab`: `points` (контур, первая точка задаёт отметку), `thickness` вниз.
- `roof`: `from`, `to` (противоположные углы на высоте карниза), `pitch` (градусы), `overhang`.
- `stair`: `from` (низ), `to` (верх), `width`, `riser` (наибольший подступенок).

## `machining`

Задание на обработку (фаза 15), необязательное поле документа: `margin`, `top`, `safe` (мм); `tools` — `{number, kind, diameter, flute, rpm, feed, plunge, stepdown, stepover}`; `operations` — `{kind: face|contour|pocket|drill|engrave, tool, …}` (пустые `lines` у гравировки — по эскизам); `post`; `origin`; `manual` — ручные операции маршрутной карты. Траектории не хранятся: они считаются по построенным телам.

## Шаг `subd`

Сглаженное тело (фаза 16): `cage` — `points` (мм), `faces` (номера углов против часовой стрелки снаружи), `creases` — острые рёбра парами номеров. Правки клетки меняют этот же шаг.

## `study`

Постановка расчёта прочности (фаза 17), необязательное поле: `material` (`young`, `poisson`, `strength`, МПа); `cell` (мм, 0 — подобрать); `fixed`, `keep` — коробки `{min, max}` в мм; `loads` — `{at, force}` (Н); `fraction`, `symmetry`, `extrude`, `thickness`, `iterations`. Результаты не хранятся; оптимизированная форма добавляется шагом импорта сетки.

