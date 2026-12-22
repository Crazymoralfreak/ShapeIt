# Assemblies

**Model → Assembly…** opens the assembly card. Every body is a part.

## Mates

Pick a face on the part to move, then Shift+click a face on the part that stays, choose the mate and press **Join the faces**. Kinds: coincident, concentric, parallel, perpendicular, tangent, distance, angle. A mate is a history step: when the part it holds on to changes, the mated part follows. The conditions of one step are solved together (`assembly.mate`). Closed loops of mates are not solved.

## Bill and instruction

Parts equal in name, material and mass share a line. The bill is saved as CSV or XLSX. The **assembly instruction** is a PDF with a page per part in the order they were made. **Exploded view on a drawing** pulls the parts apart and adds position numbers and the parts list.

## Gaps

**Check gaps** lists pairs closer than 1 mm. The requirement "Gap between parts at least" keeps watching it.

## Pipes and cables

Open **Pipe or cable**, give the points, diameter, wall (0 for a cable) and bend radius. The length and number of bends are shown below.

## Parts from other files

**Insert parts from a file…** on the assembly card copies every shown body of another document. It is a copy: later changes to that file do not come over. Equal names add up in the bill of materials.

## Fasteners

Pick the wall of a round hole and press **Socket head screw** or **Hex head bolt**. The largest size from M3 to M20 that goes through is chosen, as long as the hole is deep plus one diameter. The head seats on the end nearer your click with two mates, so the screw follows the part when it changes.
