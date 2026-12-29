# Printing and making

## Orientation, material and cost

**Orientation on the bed** (Model) suggests which way to stand the part: the first choices have less overhang and more contact with the bed. **Lay down** turns the body and drops it onto the bed.

**Print mass, cost and time** estimates from the volume and area of the selected bodies. It is an estimate; a slicer gives the exact time. The requirements "cost at most", "time at most" and "colours at most" are checked after every change.

## Lattice and relief

**Lattice inside** replaces a body by a lighter one: gyroid, Schwarz surface, honeycomb or struts, with or without a skin. **Relief from a picture** raises the selected face by the brightness of a picture. Both are ordinary history steps: they are computed again when the body changes, but the result is a mesh.

## Casting mould

**Casting mould** builds two halves with a pouring channel and pins and allows for shrinkage. You are warned about undercuts.

## Slicer and printer

**Prepare 3MF** gives bodies extruders and roles: part, modifier, no supports, supports here. PrusaSlicer, OrcaSlicer and Bambu Studio read them.

**Send to printer** works with Moonraker (Klipper), OctoPrint and PrusaLink on your local network. Send a ready G-code, or slice the model with an installed PrusaSlicer or OrcaSlicer using your settings. The printer's key is kept in the system password store. ShapeIt talks to the printer only when you press a button.

## Ears against warping

On the slicer hand-off card, **Add ears** puts discs of 5 mm radius and 0.4 mm height under the four corners of the selected body. Delete the ones you do not need in the list of bodies. Modifier and support bodies are shown seen through.

Several printers can be kept: **Add another** adds the next one, and the one to send to is chosen by its name.
