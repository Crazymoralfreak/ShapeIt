# Importing, exporting and comparing files

## Import

**File → Import…** (Ctrl+I), or drop a file on the window. ShapeIt reads:

- **STEP**: bodies with exact surfaces; each body of the file becomes a step of the history;
- **STL, 3MF, OBJ, glTF/GLB, PLY**: meshes. ShapeIt stitches points that coincide, closes small holes, turns inside-out triangles round and finds flat, cylindrical, spherical and conical regions. The body stays a mesh: its faces can be picked and measured and it takes part in booleans, but it has no exact surfaces;
- **DXF and SVG**: the drawing becomes a sketch on the XY plane: lines, arcs, circles, polylines and splines;
- **PLY and E57 point clouds**: a scan, an underlay of points (see below);
- **pictures**: through **Model → Sketch from a picture…**;
- **KiCad and IDF boards**: through **Model → Enclosure for a board…**.

After an import a card shows what was done to the mesh and what could not be read (text, pictures inside an SVG, DXF blocks with no geometry).

## Export

**File → Export…** (Ctrl+E) opens a card: the format, which bodies (all shown or the selected ones), the mesh accuracy in the document's units, and "Open after saving". **Quick export** (Ctrl+Shift+E) repeats the last export without asking.

- **STEP**: for other CAD and for making. Exact bodies go out with their surfaces. A mesh body (after a boolean the kernel could not do exactly) goes out as faces: a flat face as one polygon, a curved one as triangles.
- **STL** for any slicer; **3MF** for a slicer with the bodies' names and colours; **OBJ, GLB, PLY** for rendering and other programs.
- Sketches: **DXF** and **SVG** from the command line: `shapeit export part.shapeit outline.dxf`.

The file is written beside the target under a temporary name and renamed only at the end: a failure never leaves half a file.

## Scans and fitting surfaces

A scan is a cloud of points and takes no part in the model. **Model → Fit to the scan**: choose the kind of surface (plane, cylinder, sphere, cone) and click points. Round the click, within the reach, ShapeIt fits the surface and adds:

- a plane as a construction plane, to sketch on;
- a cylinder or cone as a construction axis; the cylinder's diameter is in the card;
- a sphere as a sphere body.

The card shows how far the points lie from the surface. If a cylinder comes out smaller than it is, widen the reach: a short arc tells its radius poorly.

## Enclosure for a board

**Model → Enclosure for a board…** reads a KiCad (`.kicad_pcb`) or IDF (`.emn`) board: its outline, mounting holes and the connectors at its edge. Set the wall, floor, clearance, standoff height and the room above the board, and ShapeIt builds a base with standoffs for self-tapping screws and openings for the connectors, a lid with a lip, and a see-through board to check the fit. The enclosure follows the rectangle round the board.

## Comparing with a file

**File → Compare with a file…** compares the open document with another `.shapeit`, STEP or mesh: bodies are paired by name, then by where they are. Each body is shown as unchanged, moved (by how much), changed (volume and faces), or only in one of the files. A body that differs only in how its faces are split, such as the same bracket as an STL, counts as unchanged.

From the command line: `shapeit diff before.shapeit after.step` (exit code 1 when they differ; `--json` for scripts).

**IGES** (`.igs`) is read and written too, with exact surfaces: solids and trimmed surfaces that close into a solid are taken from other programs.
