# Smoke test

The manual checks before every release, on top of the automated install, launch, smoke, upgrade and uninstall jobs of CI. Each line is done on Windows x64, Windows ARM64, macOS and Linux unless it says otherwise.

## Install and start

- [ ] The installer shows the ShapeIt icon; the installed program has the icon in the Start menu / Dock / application list.
- [ ] The first start shows the start screen within the cold start budget of `BUDGET.toml`.
- [ ] SmartScreen / Gatekeeper behave as `README.md` describes.

## Update

- [ ] The previous version, installed, offers this version: "Update / Later / Skip this version".
- [ ] After "Update" the program restarts in the new version; settings and recent files are kept.
- [ ] The portable copy only reports the new version.

## Work

- [ ] Each example of the start screen opens, shows its part and can be rotated, zoomed and panned smoothly.
- [ ] A box and a cylinder through it, then Subtract, give a hole; Undo brings the cylinder back, Redo cuts again.
- [ ] On a box: a corner, an edge and a face each highlight under the pointer and pick on a click; the status line shows the edge's length; an edge behind the box does not pick. Shift + click adds and takes out; a box drawn left to right and right to left picks what is inside and what it touches.
- [ ] The right-click menu on a body: Hide selected hides it, Show hidden bodies brings it back, F fits the selection to the view.
- [ ] Save, close, open from Recent: the same bodies; the `.bak` of the previous save is next to the file.
- [ ] The same file opened in a second ShapeIt is read-only and says why.
- [ ] `tests/corpus/shapeit/newer-readable.shapeit` opens to view only, names "ShapeIt 3.1.0" and offers to check for updates.
- [ ] `shapeit mcp <file>` in an MCP client (Claude Desktop or the Inspector): `run` makes a box, `viewport_image` shows it, the file changes on disk.
- [ ] With the window open, `shapeit mcp` (no file) in an MCP client: `run` makes a sphere; the window shows "Proposal from <client>" with blue, purple and orange faces and the volume change; **Accept** adds one step, **Undo** takes it back; the client's `accept` is refused until Settings → MCP clients allows it.
- [ ] Ctrl+L opens the chat; without an address it explains the setup. With a local model (Ollama) and a body selected: **Pin selection**, "make it 10 mm taller" → a proposal from the chat; the key saved in Settings is in the system keyring, not in `settings.toml`.
- [ ] `shapeit serve` prints an address; it opens the window in a browser, clicks and keys work, and the address without its secret answers 403.
- [ ] With `local-ai` next to the program and no chat address, the chat answers "add a sphere of radius 5" with a proposal; after 10 idle minutes `llama-server` is gone from the process list.
- [ ] **S** opens a sketch facing the view; Line: three clicks draw two joined lines held level and upright; typing `40` and Enter while drawing gives a 40 mm line along the pointer. Rectangle, then Dimension on its bottom edge: the value opens, `100/2` and Enter make it 50; the status says "Not fully defined" with an open circle and the degrees of freedom left. A vertical constraint on a level line is refused and named under the status. Ctrl+Z takes back one change; Done leaves the sketch; the Sketches list reopens it.
- [ ] A sketch on a selected flat face of a box lies on that face.
- [ ] In a sketch with a rectangle, Select and a click inside it tint the region; Extrude makes a 10 mm body at once and opens the card; typing 30 makes it taller; Done, then Ctrl+Z takes the whole extrusion back. Revolve (R) about a chosen line makes a ring; Esc on the card leaves nothing behind.
- [ ] A circle sketched on the top face of a box and extruded with −5 cuts a pocket; with 5 it grows a boss on the same body.
- [ ] A box, the Edges filter, a click on a top edge, Model ▸ Fillet: the edge rounds at once; radius 4 makes it bigger; Done, then Ctrl+Z takes it back. With nothing picked, Fillet says to pick edges first. Chamfer bevels the edge the same way.
- [ ] A box, the Faces filter, a click on its top face, Model ▸ Shell: the box becomes a 2 mm walled tray open at the top. Model ▸ Pattern on it: three trays in a row along X; spacing changes them at once.
- [ ] Model ▸ Mirror on a box off the origin: its reflection across the YZ plane joins it; "As a new body" makes a second body.
- [ ] Sizes in the view: a 20 mm box's edge shows "20.00 mm"; its top face shows "20.00 × 20.00 mm", the area and the perimeter; the face under the pointer gets a fainter label. View ▸ Units ▸ Centimetres turns them into "2.00 cm"; Undo brings millimetres back. Two faces selected show the gap and the angle between them.
- [ ] A double click on an edge's size label of a box opens a field; 35 and Enter make that side 35 mm in one undo step. Right click ▸ Pin sizes keeps the label with nothing selected; it follows the next change. A click on a label puts its value on the clipboard. With centimetres, the side panel, the fillet card and sketch dimensions show and take centimetres.
- [ ] Handles: a box's top face shows an arrow; dragging it up pulls the face, the value shows by the pointer and in the card, letting go is one undo step. A selected body shows X/Y/Z arrows that move it; a selected edge shows a grip that rounds it. Esc during a drag leaves nothing.
- [ ] Model ▸ Hole on a selected top face drills a 6 mm hole through; Counterbore shows an 11 mm recess 6 mm deep live; Done keeps it as one step.
- [ ] A 10 mm square in one sketch and an L of lines in another: Model ▸ Sweep with that path makes a mitred bar live; a circle and a square in two sketches: Model ▸ Loft makes a smooth body; Ctrl+Z takes either back in one step.
- [ ] A box with a hole: pick the hole's wall, drag its arrow in 1 mm (hole narrows); Model ▸ Delete hole fills it; pick a side, Model ▸ Draft 5° leans it in; ] and [ walk the faces of the selected body.
- [ ] Drag a body's arrow towards another body: it stops level with the other's side within 2 mm, not with Ctrl; the corner grip scales it with "×factor" shown.
- [ ] Toolbar: every icon is clear in the light, dark and high-contrast themes; Union is dimmed with one body; Box starts placing a box; View ▸ Toolbar hides it and it stays hidden after a restart. Right click over empty space, a face, an edge and a body: each menu offers what fits.
- [ ] Model ▸ Construction plane: a square shows 20 mm above the grid; 30° in the card tilts it; Done lists it; Sketch opens a sketch on it facing the view; Delete removes it.
- [ ] Model ▸ Cylinder: its outline follows the pointer on the grid with the coordinates by it; a click puts it there, Enter puts it beside the others, Esc leaves nothing.
- [ ] Select a box: three rings show round its arrows; dragging the blue ring turns it about Z in 5° steps with the angle by the pointer, Esc puts it back, letting go makes one step.
- [ ] Select a box: Model ▸ Copy puts one beside it, Model ▸ Scale grows it about its centre, Model ▸ Split body cuts it in two across Z; an extrusion with Through all goes right through the body.
- [ ] Help ▸ Lessons ▸ Your first part: the card shows step 1 of 4 and Model ▸ Sketch is ringed; each step moves on by itself once done; Stop and Continue go on from the same step.
- [ ] Settings ▸ Keys and mouse ▸ Like SolidWorks: middle drag turns the view, Ctrl + middle slides it, Ctrl+5 is Top, and the View menu shows Ctrl+5.
- [ ] Light and dark themes switch without a restart.
- [ ] The interface switches between Russian and English.

## The later parts

- [ ] Each of these examples opens and the card it is for shows a result: bracket → Drawing and Strength; sheet corner → Flat pattern; lidded box → Print estimate and Slicer export (with Add ears); shelf → Assembly; organiser → Machining.
- [ ] File ▸ Export writes STEP, STL and 3MF; File ▸ Import reads each back with a report.
- [ ] Building ▸ a wall with a door shows on the floor plan of a drawing and goes out as IFC.
- [ ] Smooth (SubD): a cage from a box, extrude a face, Done; Undo takes it away.

## Remove

- [ ] Uninstalling leaves no program files, settings or caches behind; autosaves of unsaved documents are offered to be kept.
