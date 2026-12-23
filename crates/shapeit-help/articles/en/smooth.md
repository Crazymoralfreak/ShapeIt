# Smooth shapes

**Model → Smooth shapes…** makes a body from a cage: a coarse net of faces the smooth surface follows (Catmull–Clark). It suits grips, cases and other flowing shapes.

## Working with it

1. Set the size and start from a box or a cylinder.
2. Click a face of the body: the cage shows over the view, sharp edges stand out.
3. Extrude, move and scale the face, cut a loop, make edges sharp or smooth. Two picked faces (click with Ctrl) can be bridged, which makes a hole or a handle.
4. "Mirrored" repeats the edit on the face mirrored over the YZ plane.

It is all one history step: after the cage changes, everything made later is rebuilt — holes, subtractions, fillets.

Points and edges of the cage can be taken with the mouse in the view: a click picks one, a drag moves it across the view. The card then moves it by numbers, and sharpens or smooths an edge. With symmetry ticked its twin over the YZ plane moves too.

## Limitations

The body is made of bicubic surfaces and goes into STEP as surfaces. Where other than four faces of the cage meet at a point, the surface is close to the smooth one but not exactly it. A cage of more than 150 four-sided faces is built as a fine mesh.

## Over MCP

`subd.new`, `subd.extrude`, `subd.move`, `subd.scale`, `subd.loop`, `subd.crease`, `subd.bridge`, `subd.move_point`, `subd.move_edge`, `subd.crease_edge`; a face is named by a point near it.
