# Privacy

ShapeIt has no account, no analytics and no telemetry. Your models, settings and chats stay on your computer.

## Outgoing connections

These are the only connections ShapeIt makes. Anything not listed here is a bug; please report it.

| Connection | When | Can be turned off |
|---|---|---|
| Update check: `https://github.com/Crazymoralfreak/ShapeIt/releases/latest/download/latest.json` | The installed copy, on start, at most once a day. The portable copy only reports a new version. | Yes, in the settings |
| Update download from the GitHub release | Only after you choose "Update" | — |
| The chat model address you entered | Only when you send a chat message and an external model is chosen. The built-in local model uses no network. | Yes: use the local model or no chat |
| 3D printers on your local network (OctoPrint, Moonraker, PrusaLink) | Only when you press "Send to printer" or "Refresh status". You enter the addresses. | Yes: do not set up a printer |

Before a chat request leaves the computer, keys, tokens, your home folder path and your user name are replaced in it.

## Local listeners

`shapeit mcp` (live mode) and `shapeit serve` listen on `127.0.0.1` only, with a one-time secret kept in a session file readable only by your user. They accept no connections from other computers.

The local chat model (the optional `local-ai` folder) runs as a separate process on `127.0.0.1` with a random key for each start. It starts with your first chat message and stops after 10 minutes without one.

## Secrets

Keys (the chat model key, printer API keys) are kept in the system keyring: Windows Credential Manager, macOS Keychain, or the Secret Service on Linux. They never go to settings files, logs or crash dumps.

## Crash reports

A crash dump is written to the local data folder after the personal data in it is replaced. ShapeIt never sends it. "Report a problem" builds an archive, shows you what is in it, and opens the issue form; you decide whether to attach it.

A diagnostic log of failed modelling steps (which command failed and what the geometry kernel said, without names or paths) is kept in the same folder, at most about a megabyte. It is never sent; its last lines are part of the problem report you see before deciding.
