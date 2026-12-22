# Smooth shapes

**Model → Smooth shapes…** makes a body from a cage: a coarse net of faces the smooth surface follows (Catmull–Clark). It suits grips, cases and other flowing shapes.

## Working with it

1. Set the size and start from a box or a cylinder.
2. Click a face of the body: the cage shows over the view, sharp edges stand out.
3. Extrude, move and scale the face, cut a loop, make edges sharp or smooth. Two picked faces (click with Ctrl) can be bridged, which makes a hole or a handle.
4. "Mirrored" repeats the edit on the face mirrored over the YZ plane.

It is all one history step: after the cage changes, everything made later is rebuilt — holes, subtractions, fillets.

## Limitations

The body is built as a fine mesh, not as NURBS surfaces. Booleans with it run on the mesh, and STEP gets triangle faces.

## Over MCP

`subd.new`, `subd.extrude`, `subd.move`, `subd.scale`, `subd.loop`, `subd.crease`, `subd.bridge`; a face is named by a point near it.
