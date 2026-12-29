# The 3D view

The view shows the model on a grid lying in the XY plane, with Z pointing up. The X axis is red, Y green and Z blue; the darker half of each axis is its negative side.

## Toolbar and right-click menu

Under the menu bar is a toolbar of frequent actions: new bodies and a sketch, changes to faces and edges, operations on bodies, undo and the view. Hover over a button for its full name and key. What cannot run now is dimmed: **Union**, for one, waits for two selected bodies. **View ▸ Toolbar** hides it, and **Names under toolbar icons** leaves only the icons.

A right click in the view opens a menu for what it points at, picking it first if it was not picked. Over empty space: new bodies, a sketch, a plane and the standard views; over a face: push/pull, offset, draft, a sketch on the face (and delete for a hole); over an edge: fillet and chamfer; over a body: move, rotate, scale, copy, mirror, pattern, shell, split; with two bodies, the booleans. At the bottom are always delete, hide and show, pin sizes, the pick filter and this help.

## A new body

Choose a body in the **Model** menu (box, cylinder, sphere, cone, torus): its outline follows the pointer on the grid in 1 mm steps. A click puts it there, its base on the grid and its middle at the click. **Enter**, or choosing the same item again, puts it beside the other bodies; **Esc** cancels.

## Moving around

| Action | Mouse | Touchpad or touch screen |
|---|---|---|
| Turn the view | Drag with the right button | — |
| Move the view | Drag with the middle button, or Shift + right button | Two fingers |
| Zoom | Wheel, towards the pointer | Pinch |

A layout like another CAD can be chosen in **Settings ▸ Keys and mouse** or on the start screen:

| Layout | Turn | Slide | Keys that change |
|---|---|---|---|
| ShapeIt, like Shapr3D | right | middle, Shift + right | — |
| Like Fusion | Shift + middle | middle, Shift + right | F fillet, H hole, F6 fit |
| Like SolidWorks | middle | Ctrl + middle, Shift + right | Ctrl+1…7 front, back, left, right, top, bottom, isometric |
| Like KOMPAS-3D | middle | Shift + middle or right | F9 fit all |
| Like Blender | middle | Shift + middle or right | Home fit all |

The wheel zooms to the pointer in every layout. Menus always show the keys of the chosen layout.

The grid adapts as you zoom: its finest lines fade out before they get too dense, and every tenth line is stronger.

## Standard views

Click a face of the cube in the top right corner, or use **View**:

| View | Key |
|---|---|
| Fit to view: the selection, or everything | F |
| Front / Back | 1 / Ctrl+1 |
| Right / Left | 3 / Ctrl+3 |
| Top / Bottom | 7 / Ctrl+7 |
| Isometric | 0 |
| Perspective or orthographic | 5 |

On macOS use ⌘ instead of Ctrl. Keys work by their place on the keyboard, whatever the layout. While you type in a field, keys without Ctrl or ⌘ go to the field.

## Picking

Click to pick what is under the pointer. With **Auto** a vertex or an edge near the pointer wins, otherwise the face under it; the buttons along the bottom of the view, or **Pick** in the right-click menu, limit a click to bodies, faces, edges or vertices. An edge or a vertex behind the model cannot be picked through it.

Without a mouse: pick a body in the list on the left, then **]** picks its next face and **[** the one before (keys by their place on the keyboard, whatever the layout). Each handle has a menu item with a card, where the value is typed.

| Action | How |
|---|---|
| Pick | Click |
| Add to the selection, or take out | Shift + click, or Ctrl + click |
| Pick everything wholly inside a box | Drag with the left button from left to right |
| Pick everything a box touches | Drag with the left button from right to left |
| Clear the selection | Click empty space, or Esc |

A box picks through the model, hidden sides included. A picked face, edge or vertex selects its body too, so a boolean or **Delete** acts on that body. The status line shows the length of a picked edge and the coordinates of a picked vertex.

Right-click for a menu: fit to view, combine bodies, delete, hide the selected bodies, show hidden bodies, clear the selection.

## Sizes

A selected edge, face or vertex gets a label beside it: an edge's length; the radius and diameter of an arc or a circle (with a cross at its centre); a flat face's area, perimeter and, for a rectangle, its sides; a cylinder's diameter and height; a vertex's coordinates. The label of what is under the pointer is fainter. A whole selected body shows its overall size and volume. With two parts selected, a dashed line shows the gap between them and, for faces and straight edges, the angle.

## Handles

What is selected gets handles — a circle at the end of an arrow:

- a flat face: an arrow along its normal; drag out to pull the face, in to push it;
- a round face (a hole, a boss): an arrow across its wall; the radius changes and the axis stays;
- edges: one grip with two pictures: drag it into the body (the rounded corner) to round, or the other way (the cut corner) to bevel; it works on all the selected edges;
- a body: three arrows along X, Y and Z (to move it along an axis) and three rings of the same colours round them: drag a ring to turn the body about its centre. The angle goes in 5° steps, 0.5° with Shift, freely with Ctrl. **Model ▸ Rotate body** does the same.

A body also has a scale grip at the top corner of its box: drag it out and the body grows about its centre, with "×factor" by the pointer. A move by an arrow lines up with other bodies: when a side of the box comes within 2 mm of the level of a side of another body, it goes exactly there; with Ctrl it does not.

While you drag, the value (an angle for a ring) is shown by the pointer and in the operation's card, where an exact number can be typed. The step is 1 mm, 0.1 mm with Shift, free with Ctrl. Esc cancels; letting go makes one step of the history, which Ctrl+Z takes back. If the operation fails, the card stays open with the reason.

A click on a label copies its value. A double click on a size that can be changed — a side of a box, the diameter of a cylinder, cone or sphere, the radius of a fillet — opens a field: Enter applies the new number as one step of the history, Esc closes the field. **Pin sizes** in the right-click menu leaves the sizes of what is selected on the model: they stay with nothing selected, follow changes to the model and are kept in the file, but not in the history. A right click on a pinned label unpins it; **Unpin all sizes** removes them all.

Numbers in the side panel, operation cards and sketch dimensions are in the document's units too. Expressions with variables are worked out in millimetres.

A "≈" means the number comes from the mesh rather than the exact shape (after the shell of a curved body, for example). **View ▸ Units** changes the document's units; it is a step of the history and can be undone, and the model itself does not change. The number of decimal places is in the settings, and **View ▸ Sizes** hides the labels.

## Fillet and chamfer

Turn on the **Edges** filter, click an edge (Shift for another), then **Model ▸ Fillet** or **Chamfer**. The card at the top left shows the result at once; change the radius (for a chamfer, the setback along the faces) there. **Done** keeps it as one step of the history, **Cancel** takes it away.

When the kernel cannot round the edges exactly — a body left as a mesh by a boolean, or a corner inside the shape — ShapeIt rounds or bevels the mesh itself. Straight and circular edges work; the sizes of such a body are marked «≈».

## Shell, mirror, pattern and hole

**Hole**: select a flat face with the **Faces** filter, then **Model ▸ Hole**. The hole goes square into the face from its middle. An empty depth goes through; a blind hole ends in a 118° drill point. A counterbore (diameter and depth for a bolt head) or a countersink (diameter and angle for a flat-head screw) can be added.

## Sweep and loft

**Sweep**: draw the profile in one sketch and the path with lines and arcs in another (on a plane or in space), then **Model ▸ Sweep** and pick the path. The profile follows the path, keeping its place relative to the path's start; corners of the path are mitred, arcs followed in small steps. The path is one open chain; the profile must not lie along it.

**Loft**: draw each section in a sketch of its own, then **Model ▸ Loft** and tick the sections. The body runs through them in history order. The profile and each section are one loop without holes; a circle and a square join smoothly.

**Shell** hollows a body. Select the body or, with the **Faces** filter, the faces to leave open (Shift for another), then **Model ▸ Shell** and set the wall thickness. The wall is measured inward. A shelled body of flat faces stays exact; one with curved faces becomes a mesh.

**Mirror** reflects the selected body in the plane across the chosen axis through the origin. The reflection joins the body; with **As a new body** it becomes a body of its own.

**Pattern** repeats the body in a row at a spacing, or round an axis through the origin. The count includes the body itself; round a full turn the copies are spaced evenly. Copies that only touch along an edge make no closed body, and the card says so. Ask the chat for another centre.

## Faces: offset, delete a hole, draft

Pick faces (the **Faces** filter) and an item in the **Model** menu:

- **Push/pull face** — a flat face along its normal, as with its arrow.
- **Offset faces** — each picked face moves along its own normal by the distance: a flat one like a push or pull, a round one changes its radius (a hole narrows or widens, a boss grows or thins).
- **Delete face** — fills a round hole for the height of its wall, or takes away a flat face such as a chamfer: the faces round it run on until they meet. The drill point at the bottom of a blind hole stays for now.
- **Draft** — flat side faces lean in by up to 45° about their lowest edge (or highest, with "Hinge at the top") against the pull direction X, Y or Z: the taper for moulding and for printing without supports.
- **Move along axis** — a move along X, Y or Z, as with an arrow.

A limit of the kernel: after a boolean a body may be a mesh, whose round faces are no longer known as round — offset or delete a hole before other operations on the body, or undo them.

## Copy, scale and split

Select a body, then in the **Model** menu:

- **Copy** — a new body beside it; the axis and distance are on the card.
- **Scale** — the body that many times larger (0.5 halves it) about its centre.
- **Split body** — a plane across the chosen axis through the body's centre, moved by the offset. The body keeps the part towards the axis; the other part becomes a new body.

The result shows at once; **Done** (Enter) keeps it as one step, **Cancel** (Esc) takes it back.

## Software rendering

When the graphics card cannot be used — in a virtual machine, over remote desktop, or with an old driver — ShapeIt draws with the processor instead and says so at the top of the view. Everything works, but large models turn more slowly. You can turn software rendering on yourself in **Settings → Graphics**.

## A point to turn about, and moving from point to point

The **Rotate** card turns a body about its middle. Press **Pick in the view** and click a corner, an edge or a face: the body then turns about that corner, the middle of the edge, or the centre of the circle or face. The point can also be typed.

In the **Move** card, **From point to point** carries the body so that the first point you click lands on the second.

## Looking inside

**X-ray** (T, or the **View** group of the toolbar) makes every body half clear and draws all its edges. One body can be made clear from its menu in the list of objects: **See-through**. There are also **Isolate** (I), **See through the rest** (O) and the section cut (X).

## Threads

Pick the round face of a hole or a rod and press **Thread** (in the toolbar beside Hole, on the right button over the face, or in the **Model** menu). The size is read from the face: a ⌀8 rod is M8, and so is a ⌀6.8 hole. Another size can be picked from the list, or a diameter and pitch of your own typed, with a length (empty: the whole face) and the end the thread starts at.

A thread is **only noted** at first: the body is unchanged, and the view shows its helix and size. With **Cut real turns** the ISO 68-1 profile is cut into the body: such a part can be 3D printed, but takes longer to rebuild.
