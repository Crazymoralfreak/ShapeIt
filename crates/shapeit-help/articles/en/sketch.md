# Sketch

A sketch is curves on a plane that bodies are made from later. To start, press **S** or choose **Model → Sketch**. With a flat face selected the sketch lies on it; otherwise on the XY plane. The view turns to face the sketch.

## Drawing

Choose a tool on the bar at the top of the viewport: line, rectangle, circle, three-point arc, polygon, point.

- A click places a point. Lines go on from the end of the last one; clicking a point that is already there closes the outline.
- A line drawn nearly level or upright is held so.
- The pointer snaps to points, midpoints, centres, intersections and curves; a note beside it says to what.

## Typing

While drawing, type a number and press **Enter**:

- one number: the length of a line along the pointer, a circle's radius, a square's side;
- two numbers separated by a semicolon: a point's coordinates (`20;10`) or a rectangle's width and height.

The decimal separator is a comma or a point: `12,5` and `12.5` are the same. Expressions work: `40/2`, `2*(10+3.5)`. **Esc** takes back a step, then clears the selection, then the tool.

## Dimensions

The **Dimension** tool: a click on a line sets its length, on a circle or arc its radius. Its value opens at once. Double-click any dimension to open it again.

## Status

At the bottom left you see whether the sketch is defined:

- a check mark in a green circle: **fully defined**, nothing can move;
- an empty circle: **not fully defined**, with the degrees of freedom left; curves and points that can move are in the accent colour;
- a cross: **constraints conflict**. Such a change is not taken: the sketch stays as it was, and the note under the status names what is in the way.

## Editing

- **Select**: a click selects a point or a curve, Shift adds to the selection, Delete removes it. Drag a free point with the mouse; what is held stays.
- **Trim**: a click on a piece of a curve between crossings removes it.
- **Construction**: makes a curve construction geometry (dashed): it helps building but bounds no region.

Every change of the sketch is undone with one **Ctrl+Z**. In the history the whole sketch is one step. **Done** leaves sketch mode; reopen a sketch from the Sketches list on the left.

## Construction planes and axes

**Model ▸ Construction plane** makes a plane from XY, XZ, YZ, another construction plane or the flat face selected: moved by an offset and, unless it is a face, turned by an angle round its X axis. **Model ▸ Construction axis** makes an axis along X, Y or Z through the middle of what is selected (or the origin), or along the normal of the face selected. With three corners selected the plane goes through them at once; two parallel faces give the plane midway, two corners an axis through them. A plane made from a face goes with that face when the model changes. They show in the 3D view and in the Construction list on the left: **Sketch** opens a sketch on a plane and turns the view to it, **Delete** removes one as a step of the history. Through MCP every way is there: offset, three points, point and normal, at an angle round a line, midway between two planes, across a line, through a line and a point; an axis by two points, a point and a direction, where two planes cross, or across a plane.

## Extrude and revolve

A click of **Select** inside a closed outline chooses that region (it is tinted stronger); Shift adds another. **Extrude** (E) pulls the chosen regions, or all of them when none is chosen; an outline inside an outline is then a hole. **Revolve** (R) turns them about the chosen line or a sketch axis.

The card at the top left changes the body at once: distance (negative for the other way), symmetric, through all (right through every body, no distance; Other way turns it round), axis and angle, and the result — a new body, join, cut or intersect. On a face of a body, Automatic joins when you pull out and cuts when you push in. **Done** (Enter) keeps it as one step of the history, **Cancel** (Esc) takes it away.

## Plane, moving and snapping

The **XY**, **XZ** and **YZ** buttons of the sketch bar lay the sketch on the ground, front or side plane; the view turns to it and the plane shows its grid. With the view already looking from the front or the side, a new sketch opens on that plane.

With the select tool choose a shape (click inside it, or double click one of its lines): the arrows move it along the plane’s axes, the dot in the middle freely, the ring turns it, the squares at the corners scale it; a line can be dragged too. **Ctrl+A** takes everything. A click on a body away from the sketch finishes the sketch and chooses the face. What was built on the sketch follows the shapes moved.

The magnet button opens snapping: to points and curves, to guides, to the grid with a step of your own, the angle step of lines and turning, and whether the grid is drawn. Hold **Alt** to let go of the steps.
