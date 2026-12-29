# Sheet metal

A sheet metal part is a body of constant thickness made of flat walls joined by bends. ShapeIt remembers how the part is bent, so it can give you its flat pattern, its bend table and a nesting on stock sheets right away.

## Sheet from a sketch

Draw the closed outline of the base wall and choose **Model → Sheet from sketch**. In the card, set:

- the **thickness**;
- the **inner bend radius** — an empty field means "same as the thickness";
- the **material** — steel, aluminium, stainless or copper. It sets the K factor: where the neutral layer lies in the thickness.

The material grows along the sketch's normal.

## Flange and hem

Select a straight edge of the sheet and press **Flange**. In the card:

- the **flange length** past the bend;
- the **angle**, 1–180°;
- the **radius** — an empty field takes the sheet's radius;
- the **inset from the ends** — shortens the flange at both ends so neighbouring flanges do not collide at the corner;
- **bend the other way** — the flange goes away from the material's side.

**Hem** folds the edge back onto itself. The **gap between layers** defaults to the thickness.

## Fold on a line and cut

**Fold on line** folds a wall along the first line of the last sketch drawn on its face. The part to the left of the line moves; **Fold the other part** switches the side.

**Cut in sheet** cuts through a wall along the regions of a sketch on its face.

## Flat pattern

**Model → Flat pattern** shows the flat blank:

- blue dashes are bends up, orange dashes are bends down, each with its number;
- the bend table gives angle, radius, direction, bend line length and allowance;
- the bending rules are checked: a flange shorter than four thicknesses, a cut closer to a bend than 2.5 thicknesses plus the radius, a radius smaller than the thickness.

**Save DXF…** writes the pattern 1:1 in millimetres, on layers `OUTLINE`, `CUTS`, `BEND_UP` and `BEND_DOWN`. If walls of the pattern lie on each other, the step that caused it is marked as failed.

## Nesting

**Model → Nesting** lays the flat patterns of all sheet parts out on stock sheets:

- the sheet size and the gap between parts;
- turns — none, by 90° or by 45°; **follow the grain** allows a 180° turn only;
- how many of each part.

ShapeIt shows how many sheets it takes and how much of them is used. **Save DXF…** writes each sheet on its own layer, `SHEET_N`.

Parts are packed by their bounding rectangles, in rows. This is fast and never overlaps, but odd-shaped parts lose their corners.

## For AI and scripts

The `sheet.*` commands (group `sheet` in MCP), and the `flat_pattern` and `nesting` tools.
