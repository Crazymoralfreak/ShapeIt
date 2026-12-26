# Architecture

ShapeIt is one Rust workspace that builds one executable, `shapeit`. Without arguments it opens the window; subcommands (`shapeit mcp`, `shapeit serve`, `shapeit run`, `shapeit export`) run without it. The full plan, with the reasons behind each part, is in [docs/PLAN.md](docs/PLAN.md).

## Layers

```
shapeit (binary)          window, subcommands, update, crash handling
  shapeit-app             panels, viewport, chat, the command palette
  shapeit-ui-kit          design tokens, themes, shared dialogs
  shapeit-mcp / -serve    local MCP server, browser mirror
  shapeit-document        document, history, variables, requirements, .shapeit files
  shapeit-core            facade over the kernel; every kernel call is isolated
  kernel/                 fork of the monstertruck B-rep kernel (itself a fork of
                          truck); a workspace of its own, see kernel/README.md
```

Lower layers never depend on higher ones. Everything the window can do goes through the command registry, so the same commands are reachable from the keyboard, the chat, MCP and scripts.

## Rules that shape the code

- Library crates deny `unwrap`, `expect` and `panic`; errors reach the user as "what happened / what to do".
- No polling when idle: the window redraws only on input or animation.
- All user-visible text is in Fluent files (Russian and English); colours come only from theme tokens.
- The network is used only as listed in [PRIVACY.md](PRIVACY.md); secrets live in the system keyring.
- Heavy assets (materials, HDRI, examples, fonts) ship as files in `assets/` next to the executable, listed in `assets/catalog.json` with their licence and SHA-256.

Present now: `shapeit`, `shapeit-app`, `shapeit-ui-kit` (themes as TOML in `themes/`), `shapeit-i18n` (Fluent text in Russian and English), `shapeit-commands` (the command registry), `shapeit-settings` (folders, portable mode, settings file), `shapeit-numbers` (numbers with a decimal comma, and expressions), `shapeit-solver` (the constraint solver: Gauss-Newton by connected parts, freedom and conflicts), `shapeit-sketch` (sketches on a plane and in space: constraints, dimensions, regions, snaps, editing tools), `shapeit-render` (camera, grid and viewport drawing with wgpu, also without a window), `shapeit-core` (the facade over the kernel in `kernel/`: bodies, booleans with a mesh fallback, meshes, every kernel call isolated), `shapeit-document` (steps, history, rebuild, `.shapeit` files, document commands), `shapeit-cam` (2.5D toolpaths from the part, their simulation and G-code), `shapeit-subd` (cages and their Catmull-Clark surfaces), `shapeit-topopt` (elasticity on cubic cells, shape optimisation, CalculiX decks), `shapeit-kernel-probe` (the kernel trial), `shapeit-mcp` (the MCP server behind `shapeit mcp`, on a file or on the open window), `shapeit-chat` (the chat with an OpenAI-compatible model), `shapeit-serve-protocol` (what the browser of `shapeit serve` sends, and the checks of its requests), `shapeit-update` (signed updates), `shapeit-assets` (the checked asset catalogue), `shapeit-help` (built-in help), `shapeit-learn` (lessons: steps, what finishes them, and a rehearsal CI runs), `shapeit-redact` (removing private data from reports), `shapeit-secrets` (the system keyring), `shapeit-system` (system accent and contrast), `shapeit-testkit` (test helpers), and `xtask` (repository checks). The other crates appear as the phases of the plan add them; this file is updated in the same pull request.
