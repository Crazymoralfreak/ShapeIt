# Parts, blanks and scripts

## The parts library

**Model → Parts library** (or the Parts button in the toolbar) opens standard parts: fasteners, bearings, pulleys and belts, sprockets, profiles, springs. Their sizes come from ISO and GOST tables. Find a part by searching or by group and click its tile: the part goes in as one step.

The part's card at the right changes its sizes. When the part has a calculation (a bolt by VDI 2230, a bearing by ISO 281, a gear by Lewis and Hertz, a spring by EN 13906), the card shows its result and safety factor. **Keep as a requirement** turns the factor into a requirement: if a size or a load later changes so that the margin is not enough, the requirement turns red.

The lesson **Threads and fasteners** (Help → Lessons) walks through a clearance hole, the bolt and its check.

## Frames of profile bars

Draw a sketch in space made of lines and press **Frame** (Model → Frame from profiles). A profile goes along each line (aluminium 2020…4080, tube, angle). Where two lines meet the ends are mitred; where three or more meet they are cut square. The frame's card shows the cut list: lengths, cut angles and the total.

## Your blanks

Any document can be saved as a blank: **File → Save as blank…**. Tick the variables that become parameters and give each a kind (length, angle, number) and a range.

Blanks appear in the library under **★ My blanks**, with a picture drawn from the blank itself. A click puts the blank in as one step, and its card sets the parameters. The document keeps a copy of the blank, so the file opens on another computer too. The tile's context menu exports or deletes a blank; **Import…** adds one made by someone else.

## Scripts

**Model → Script…** opens the editor of Rhai scripts. A script calls the same commands as the chat and MCP:

- `run("model.box", #{ size: [20, 20, 10] })` makes a step and gives its id (`"b3"` for a body, `"s3"` for a sketch);
- `param("side", 120, 40, 400)` is a number set later in the step's card (default, least, most);
- `variable("wall")` reads a variable of the document;
- `print(text)` writes a line under the editor.

A script runs in one of three ways:

- **Insert as a step**: the script's bodies become one step of the history and its parameters the fields of its card. The step is built again whenever a parameter changes.
- **Run on the document**: the script's steps go into the open document as one change, which Ctrl+Z undoes.
- **Save as a command**: the script appears in the command finder (Ctrl+K) and in the view's context menu under Your scripts.

An error is shown on its line with what to do about it. A script runs in a sandbox: no files, no network, no modules, with limits on operations and time. An endless loop ends by itself, and **Stop** ends it at once.

The example **Hexagonal shelf** (Examples in the editor) is a generator with the side, the depth and the wall as parameters.

## Finding a command

**Ctrl+K** searches every command of the program: start typing a name, the arrows choose, Enter runs it. At the right you see the menu it is in and its shortcut.
