# Smoke test

The manual checks before every release, on top of the automated install, launch, smoke, upgrade and uninstall jobs of CI. Each line is done on Windows x64, Windows ARM64, macOS and Linux unless it says otherwise.

## Install and start

- [ ] The installer shows the ShapeIt icon; the installed program has the icon in the Start menu / Dock / application list.
- [ ] The first start shows the start screen within the cold start budget of `BUDGET.toml`.
- [ ] SmartScreen / Gatekeeper behave as `README.md` describes.

## Update

- [ ] The previous version, installed, offers this version: "Update / Later / Skip this version".
- [ ] After "Update" the program restarts in the new version; settings and recent files are kept.
- [ ] The portable copy only reports the new version.

## Work

- [ ] Each example of the start screen opens, shows its part and can be rotated, zoomed and panned smoothly.
- [ ] A box and a cylinder through it, then Subtract, give a hole; Undo brings the cylinder back, Redo cuts again.
- [ ] Save, close, open from Recent: the same bodies; the `.bak` of the previous save is next to the file.
- [ ] The same file opened in a second ShapeIt is read-only and says why.
- [ ] `tests/corpus/shapeit/newer-readable.shapeit` opens to view only, names "ShapeIt 3.1.0" and offers to check for updates.
- [ ] `shapeit mcp <file>` in an MCP client (Claude Desktop or the Inspector): `run` makes a box, `viewport_image` shows it, the file changes on disk.
- [ ] Light and dark themes switch without a restart.
- [ ] The interface switches between Russian and English.

## Remove

- [ ] Uninstalling leaves no program files, settings or caches behind; autosaves of unsaved documents are offered to be kept.
