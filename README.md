# ShapeIt

[Русский](README.ru.md)

[![CI](https://github.com/Crazymoralfreak/ShapeIt/actions/workflows/ci.yml/badge.svg)](https://github.com/Crazymoralfreak/ShapeIt/actions/workflows/ci.yml) ![Apache 2.0](https://img.shields.io/badge/license-Apache--2.0-blue) ![Windows, macOS, Linux](https://img.shields.io/badge/platforms-Windows%20%7C%20macOS%20%7C%20Linux-lightgrey)

**A native CAD program that runs on your computer:** sketches, solids, history, sheet metal, assemblies, drawings, printing and machining — with the same commands in the window, on the command line and for AI agents over MCP.

**[Download the latest release](https://github.com/Crazymoralfreak/ShapeIt/releases/latest)**

![A sketch becomes a plate with rounded corners and holes, then turns around](docs/media/hero-en.gif)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/media/modelling-dark-en.png">
  <img alt="The ShapeIt window with a pair of gears" src="docs/media/modelling-light-en.png">
</picture>

## What it does

### Modelling

- 2D and 3D sketches with constraints and dimensions; extrude, revolve, sweep, loft, holes, fillets, chamfers, shell, mirror, patterns.
- Direct editing with handles in the view, sizes and areas shown on what you pick, units mm, cm, m or inches.
- History with variables, design variants, requirements that are checked as you work, versions and crash recovery.
- A parts library (fasteners, bearings, gears, pulleys, profiles) with calculations, and your own scripts.

### Drawings

Views with hidden lines, sections, details, dimensions with tolerances, flat patterns, parts lists; ESKD, ISO and ASME sheets; SVG, DXF and PDF.

![A drawing of a bracket](docs/media/drawing-en.png)

### Sheet metal

Flanges, hems and cuts, the flat pattern with a bend table, DXF for cutting and nesting on stock.

![A sheet corner and its flat pattern](docs/media/sheet-en.png)

### 3D printing

Checks and orientation, time and price estimate, supports and modifiers, 3MF for PrusaSlicer and OrcaSlicer, sending to a printer.

![The printing estimate of a lidded box](docs/media/printing-en.png)

### Assemblies

Mates, screws that seat themselves in holes, exploded views, bill of materials, assembly instructions.

![A bookshelf assembly](docs/media/assembly-en.png)

### Machining

2.5D toolpaths (facing, contours, pockets, drilling, engraving), simulation, G-code for GRBL, LinuxCNC, Mach and Marlin laser.

![Toolpaths for an organiser](docs/media/machining-en.png)

### Strength

A built-in solver for stress and shape optimisation, and CalculiX decks for a second opinion.

![Strength analysis of a bracket](docs/media/strength-en.png)

### And also

- A chat and an MCP server: an agent proposes a change, you see the difference and accept it or not.
- STEP in and out; STL, 3MF, OBJ, glTF, PLY, DXF, SVG; a part from a drawing (DXF or vector PDF).
- Walls, doors, windows, floor plans and IFC export; subdivision modelling.
- Materials, a realistic view, pictures, GIF and video, a viewer in one HTML file, AR files.
- Interface in English and Russian, eight themes, lessons and help inside.

## Limits of 1.0

- No IGES or DWG. A body made by several boolean operations may become faceted: its round faces are then triangles in STEP.
- Subdivision bodies are fine meshes, not NURBS.
- G-code has not been run on a real machine; printer hand-off and AR have been tested with files and emulators only.
- The full list is in [docs/PROGRESS.md](docs/PROGRESS.md) (in Russian).

## Download

Builds are on the [releases](https://github.com/Crazymoralfreak/ShapeIt/releases/latest) page of this repository. GitHub releases are the only distribution channel.

- `ShapeIt_<version>_windows_x64-setup.exe`, `ShapeIt_<version>_windows_arm64-setup.exe` — installers for the current user, no administrator rights needed.
- `ShapeIt_<version>_windows_x64_portable.zip`, `ShapeIt_<version>_windows_arm64_portable.zip` — portable copies that keep their data next to themselves.
- `ShapeIt_<version>_macos_arm64.dmg`, `ShapeIt_<version>_macos_x64.dmg` — disk images for Apple Silicon and Intel.
- `ShapeIt_<version>_linux_x64.AppImage`, `ShapeIt_<version>_linux_x64.deb`.

The files are not signed with a code signing certificate. Windows SmartScreen shows a warning on the first start, and macOS Gatekeeper asks before the first open.

Supported systems: Windows 10 22H2 and later (x64 and ARM64), macOS 13 and later, Ubuntu 22.04 and later.

## Privacy

ShapeIt has no account and sends no telemetry. It uses the network only for update checks (which can be turned off) and for what you set up yourself. The full list is in [PRIVACY.md](PRIVACY.md).

## Building from source

```
cargo build --release
```

The executable is `target/release/shapeit`.

## License

Apache License 2.0, see [LICENSE](LICENSE) and [NOTICE](NOTICE).
