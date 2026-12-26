# Building

**Model → Building…** builds walls, doors, windows, floor slabs, gable roofs and straight stairs. Each element is a history step you can change or switch off.

## Building a house

1. **Wall**: set the floor level, start and end, height and thickness, then **Build**.
2. **Door** and **Window**: click a face of the wall or choose it in the list, set the distance from the start of the wall and the sizes. The opening is cut out of the wall, and the leaf or pane becomes a body of its own.
3. **Floor slab**: an outline of "X Y Z" points separated by ";". The slab lies under the floor level.
4. **Roof**: two opposite corners, pitch and overhang. The ridge runs along the longer side.
5. **Stairs**: start and end, rising by the storey height. The card shows the number of steps, the riser and the tread.

## Floors, plans and IFC

Floors are the levels that walls, slabs and stairs stand on.

- **Plan on a drawing** — a top view cut 1200 mm above the chosen floor. The "Floor plan" check box in the drawing window brings the usual view back.
- **Export IFC…** — an IFC4 file with storeys, walls, doors, windows, slabs, roofs and stairs.

## Limitations

- Do not move or rotate a wall with openings: an opening is cut along the line the wall was built on.
- Walls join by themselves: two walls sharing an end are mitred, and a wall ending on the middle of another stops at its face. Crossings and three walls ending at one point are left as drawn.
- IFC carries the geometry as triangle meshes, without layers or material properties.
- IFC cannot be imported.

## Over MCP

The commands `bim.wall`, `bim.door`, `bim.window`, `bim.slab`, `bim.roof`, `bim.stair` go to the `run` tool. A floor plan: `drawing` with `floor`. IFC: `export` with an `.ifc` path.

**IFC import** goes through File → Import: every element of the building arrives as a mesh body with its name. Face sets, faceted bodies, extruded profiles and mapped copies are read; curved exact surfaces are not, and openings are not cut out of their walls — the program says so after the import.
