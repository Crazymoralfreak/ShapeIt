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

- [ ] Light and dark themes switch without a restart.
- [ ] The interface switches between Russian and English.

## Remove

- [ ] Uninstalling leaves no program files, settings or caches behind; autosaves of unsaved documents are offered to be kept.
