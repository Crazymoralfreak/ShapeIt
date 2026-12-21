# ShapeIt

[Русский](README.ru.md)

A native CAD application for Windows, macOS and Linux in the spirit of direct, touch-friendly modelling: sketches, solids, history with variables, assemblies, drawings, and export for 3D printing and machining. Everything runs on your computer. The same commands are available in the window, from the command line and to AI agents through a local MCP server.

**Status: early development.** There is no release to download yet. The plan of the work is in [docs/PLAN.md](docs/PLAN.md) (in Russian).

## Download

When the first version is out, it will be on the [releases](https://github.com/Crazymoralfreak/ShapeIt/releases/latest) page of this repository. GitHub releases are the only distribution channel.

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
