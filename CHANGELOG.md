# Changelog

All notable changes to ShapeIt are recorded here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), versions follow [Semantic Versioning](https://semver.org/). Entries are generated from Conventional Commits with `git-cliff` and edited by hand.

## [Unreleased]

### Added

- The `shapeit` executable: a window with a start screen and a File menu; `mcp`, `serve`, `run` and `export` subcommands report that they are not available yet. Command line help is in the language of the interface.
- Eight built-in themes — Light, Dark, two High contrast, Graphite, Drafting, Blueprint, Warm — plus following the system, and five accent colours; every combination is checked for contrast, and the comparison colours for colour blindness.
- Settings window (Ctrl+,): theme, accent, language. Settings are saved at once; a portable copy keeps them next to itself; a broken settings file is set aside and reported.
- Keyboard shortcuts work by key position, so they work with the Russian layout too.
- Numbers can be typed with a decimal comma or point.
- Continuous integration on Windows x64 and ARM64, macOS and Linux: formatting, lints, tests, interface tests, release build, dependency licences, checks for untranslated text and colour literals.
- Repository files: license, notice, privacy, security, smoke test and budget files, the work plan.
