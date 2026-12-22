# History and variables

## Variables

A variable gives a size a name: `wall = 2`, `width = 60`, `hole = width / 10`. Open the **Variables** tab of the left panel and press **+ Add**.

- A name starts with a letter, then letters, digits and `_`. Names of functions (`sin`, `max`…) and ids such as `b1` cannot be used.
- The value is a number or an expression. An expression may use only the variables above it; the ↑ ↓ arrows change the order.
- Lengths are in millimetres, angles in degrees.
- Under each variable are its value and how many steps use it.

For a step to follow a variable, type an expression instead of a number: `2*wall`, `width - 2*wall`. When the variable changes, every such step is made again and the model rebuilds. Changing a variable is one entry of undo (Ctrl+Z).

If you delete a variable a step uses, the step shows an error and the model stays as it was before that step. Bring the variable back and the error goes.

## Variables from the chat and MCP

The chat and outside agents set variables with `var.set`, `var.rename` and `var.delete`, and write expressions in the numbers of other commands: `{"size": ["2*wall", 40, "wall"]}`.

## History timeline

Along the bottom of the view is the timeline: each step of the model with its icon and number. A click selects the step's body; a double click on a sketch opens it. Hover to see how long the step took to build and its error, if any (a red dot).

Right-click a step:
- **Suppress** — the model is built without the step; the step stays, crossed out.
- **Roll back to here** — the steps after it are kept but not built; new steps go right after the marker. **Roll to the end** undoes the rollback.
- **Delete step** — removes the step; steps that used its body show an error.

All of this undoes with Ctrl+Z. Hide the timeline with **View → History timeline**.

## Why is it slow

**View → Why is it slow…** shows how long each step took in the last rebuild, the costliest first, with its share of the whole. Under a step are hints: many edges in one fillet, a pattern of many copies, work on a mesh body, following variables. A click on a row selects the step's body. The times stay on this computer.

## Requirements

A requirement is a check the model must pass: **fits the printer bed**, **volume at most / at least**, **size along an axis at most**, **number of bodies at most**, **no bodies overlap**. Open the **Requirements** tab of the left panel → **+ Add**.

- Limits may be expressions of variables: `bed`, `2*wall`.
- Volume and size are for all bodies or the one chosen.
- Every requirement is checked after every change. Its badge says it in a word and a mark: ✓ met, ✕ not met, ? not checked — and shows the value now.
- The status line has a summary; click it to open the tab.

The chat and MCP add requirements with `req.add` and remove them with `req.delete`.

## Versions and autosave

**File → Versions…** keeps the document as it is now under a name, inside the same file. **Go back** returns the model to a version; the current state is kept first as a version named "Before going back", so nothing is lost. **Delete** asks a second time.

While there are unsaved changes, ShapeIt writes a copy to its data folder 15 seconds after the last change. If it closes unexpectedly, the next start shows **Recover unsaved work**: open the document or delete the copy. Saving or a normal exit removes the copy.

## Design variants

A variant is another branch of the history in the same document: a case with ribs and without, say.

- **+ Variant** at the left of the history strip makes a variant from the end of the history: everything so far is shared, and each goes its own way after.
- **New variant from here** in a step's menu: the steps up to it are shared, and the later ones are copied into the new variant as its own, to change without touching the original.
- A change to a shared step in one variant reaches the others.
- Switch with a click on the variant's letter. Right-click: **Rename**, **Make main**, **Compare with the one in use** (the other variant is shown over it like a proposal: added, changed and removed are labelled and hatched; **Switch to it** switches), **Delete variant** (asks twice).
- **Copy to variant** in a step's menu adds a copy of the step at the end of another variant.
- Variables, requirements and versions belong to the whole document.

The chat and MCP work with variants through `variant.*` commands; the AI can propose a change as a variant of its own.

## Configurations

A configuration is a named set of variable values: a small and a large version of one part. The **Configurations** section is under the variables in the **Variables** tab.

- **+ Row** adds a configuration holding the values now.
- A click on a configuration's card sets the variables to its values and the model is rebuilt. The chosen one is marked.
- **File → Import CSV or XLSX…**: the first row of the table names the configurations column and the variables; the configurations follow. An empty cell leaves the variable as it is. A decimal comma and a point read the same.
- **File → Export…** saves the table as XLSX or CSV.

The chat and MCP apply a configuration with `var.configuration`.
