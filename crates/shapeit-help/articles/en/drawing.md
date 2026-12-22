# Drawings

**File → Drawing…** or the **Drawing** button of the toolbar opens a sheet: front, top, left and isometric views with hidden lines, overall sizes, diameters and centre marks, the frame and the title block.

On the left choose the format (A4–A0), scale, views and section, and fill in the title block and technical requirements. The **standards check** says what ЕСКД still wants, naming the standard; some remarks are fixed by a button.

A note with a leader: pick a face, open the drawing, type the text and press **Attach to the picked place**.

**PDF**, **DXF** and **SVG** save the sheet. PDF and DXF keep the lines on layers. The settings of the sheet are kept in the document, and the views always follow the model.

The chat and MCP do the same with the `drawing` tool.

## A part from a drawing

**File → Part from a drawing…** reads a DXF or vector PDF of one sheet of one part and proposes the history that builds it. The check window shows the sheet (the main view coloured), what will be made, and what was read and what was assumed. Written sizes win over the lengths of lines. Nothing changes until **Create the part**.

Assembly drawings, sections, breaks and scans are not read. Save a DWG as DXF in the program that made it.

On the command line: `shapeit from-drawing drawing.dxf part.shapeit`.
