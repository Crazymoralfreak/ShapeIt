# AI agents and proposals

ShapeIt speaks MCP, so Claude Desktop, Cursor and other agents can read and change your model.

## Connect an agent

Add ShapeIt to the agent's MCP servers with the command `shapeit mcp`.

- **With a window open**, the agent works on the document of that window and sees what you selected.
- **With a file**, `shapeit mcp part.shapeit` works on the file without a window, and every change is written at once.

The window listens only on this computer, and an agent needs the one-time secret the window writes into your data folder.

## Chat

*View → Chat* (Ctrl+L) opens the chat beside the view. With the *Local AI* archive unpacked as the folder `local-ai` next to the program, it works with no setup: a small model runs on this computer and nothing leaves it. It handles simple edits; for complex ones connect a stronger model. To connect one, in *Settings* enter the address of an OpenAI-compatible API (a local server such as Ollama or LM Studio works), the model's name and its key. The key is kept in the system keyring.

- **Pin selection** tells the model what you selected, so you can say "round this edge" without ids.
- The model reads the document with the same tools as an agent, at most 24 calls an answer.
- Before a request leaves the computer, keys, your home folder and user name are removed from it.

## Proposals

What an agent changes in an open window is a **proposal**: your document stays as it is until you decide.

- The view compares: **added** faces plain blue, **changed** faces hatched purple, **removed** faces cross-hatched orange on the old body seen through.
- The bar above the view says who proposed it, what it changes, and how the volume and size change.
- **Accept** makes it one step of undo. **Reject** drops it.
- If you change the document meanwhile, the proposal is out of date: **Play again** applies its changes to the document as it is now.

An agent cannot accept its own proposal unless you allow it in *Settings → MCP clients*.
