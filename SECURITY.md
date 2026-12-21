# Security

## Reporting a vulnerability

Please report security problems privately through [GitHub security advisories](https://github.com/Crazymoralfreak/ShapeIt/security/advisories/new), not in public issues. Include the version, the system, and the steps or a file that reproduces the problem.

You will get an answer within a week. A fix is released as a new version; the advisory is published after the update is available.

## Supported versions

Only the latest release receives security fixes. The installed copy updates itself (see [PRIVACY.md](PRIVACY.md)); the portable copy reports new versions.

## What counts

- Code execution, file access outside what you opened, or network access outside [PRIVACY.md](PRIVACY.md) caused by a crafted file (`.shapeit`, STEP, STL, 3MF, DXF and the other formats ShapeIt reads), a script, an MCP request or a `serve` connection.
- Secrets leaking into files, logs, crash dumps or chat requests.
- Bypassing the signature check of updates.
