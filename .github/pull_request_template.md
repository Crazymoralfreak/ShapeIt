## What and why

<!-- One or two paragraphs. Link the phase of docs/PLAN.md. -->

## Screenshots

<!-- Interface changes: before and after, light and dark theme. -->

## Definition of Done

- [ ] All CI checks are green, including install / launch / smoke on the three systems
- [ ] Upgrade from the previous version works (settings, recent files, `.shapeit` open)
- [ ] Offline scenario checked
- [ ] `BUDGET.toml` not exceeded, regression under 10%
- [ ] No hard-coded strings; Russian and English added
- [ ] No new hotkey collisions; shortcuts work with the Russian layout
- [ ] New number fields accept a decimal comma
- [ ] New commands have a help article in Russian and English
- [ ] Light and dark themes checked, screenshots above; other themes pass the contrast check; no colour literals in code
- [ ] Errors tell the next step
- [ ] No `unwrap()` on paths that handle external data
- [ ] Wiki page updated in this pull request
- [ ] `CHANGELOG.md` updated
- [ ] New network activity is listed in `PRIVACY.md`
- [ ] New assets are in `assets/` with an entry in `catalog.json` (licence, SHA-256) and the author in `NOTICE`
