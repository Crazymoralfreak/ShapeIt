# Machining

**Model → Machining…** makes 2.5D milling toolpaths from the part itself, shows them from above, estimates the time and saves G-code.

## Steps

1. Set the stock allowances.
2. Choose what to cut: the top face, pockets and openings, round holes with a drill, the outside contour with holding tabs, engraving of sketches on level planes.
3. Set the tool diameters. Cutting data follows the diameter and suits soft materials.
4. Choose the post-processor (GRBL, LinuxCNC, Mach3/4, Marlin for a laser) and the part zero. Z0 is always the top of the stock.
5. **Compute** and read the warnings.
6. Save the G-code and, if needed, the route card (ГОСТ 3.1118) as PDF or XLSX.

The job is kept with the document: after changing the part, compute again.

## Before cutting

ShapeIt sends nothing to a machine. Check the path and the zero point on the machine itself, make a dry run above the part, and make sure the cutting data suits your material and tool.

## Limitations

- From above only: undercuts and sloped surfaces are not machined.
- Pockets and the outside contour are entered along a ramp on the path (no steeper than 1 in 15), which in a small ring is a helix. Facing starts outside the stock; engraving and drilling plunge straight. Pockets are cleared in rings, not adaptively.
- The simulation checks gouges and rapid moves on a height map; the holder and the vice are not modelled.
- The route card is a simplified form: the same columns in meaning, not the exact ГОСТ blank.

## Over MCP

The `machining` tool: without `path` it only simulates; with `.nc` it writes G-code, with `.pdf`, `.csv`, `.xlsx` the route card.
