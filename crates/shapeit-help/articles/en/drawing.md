# Drawings

**File → Drawing…** or the **Drawing** button of the toolbar opens a sheet: front, top, left and isometric views with hidden lines, overall sizes, diameters and centre marks, the frame and the title block.

On the left choose the format (A4–A0), scale, views and section, and fill in the title block and technical requirements. The **standards check** says what ЕСКД still wants, naming the standard; some remarks are fixed by a button.

A note with a leader: pick a face, open the drawing, type the text and press **Attach to the picked place**.

**PDF**, **DXF** and **SVG** save the sheet. PDF and DXF keep the lines on layers. The settings of the sheet are kept in the document, and the views always follow the model.

The chat and MCP do the same with the `drawing` tool.

## Marks and dimensions

Under **Add to the drawing**, pick an edge, a face or corners in the model and add:

- a **Dimension** between two points; the Text field takes a tolerance: `±0.1`, `H7`;
- a **Leader**: thread, weld (ГОСТ 2.312), roughness (ГОСТ 2.309), datum, flatness or perpendicularity;
- a **Detail view**, a part of the front view drawn larger; Value is the radius taken, in millimetres.

**Flat pattern** puts the outline of a sheet-metal part on the sheet with its bend lines and table.

**Standard** switches the conventions: ЕСКД (first angle, the ГОСТ 2.104 title block), ISO, or ASME (third angle, decimal points). The standards check covers ЕСКД only.

The same annotations show as labels in the HTML viewer of the model. STEP carries them as text properties with their points (no graphics); IGES and meshes do not.

## A part from a drawing

**File → Part from a drawing…** reads a DXF or vector PDF of one sheet of one part and proposes the history that builds it. The check window shows the sheet (the main view coloured), what will be made, and what was read and what was assumed. Written sizes win over the lengths of lines. Nothing changes until **Create the part**.

Assembly drawings, sections, breaks and scans are not read. Save a DWG as DXF in the program that made it.

On the command line: `shapeit from-drawing drawing.dxf part.shapeit`.

Holes seen face on get centre lines and a leader with their diameter (⌀), equal ones counted together; roundings and arcs get a leader with their radius (R).

## A sheet for every part

With **A sheet for each part** the drawing becomes a set: the first sheet shows the whole model with positions and the parts list, then each part has a sheet of its own with its views, dimensions, designation (that of the assembly and the position), material and mass. The buttons above the picture turn the pages. PDF is one file with every sheet; DXF and SVG are one file a sheet.
