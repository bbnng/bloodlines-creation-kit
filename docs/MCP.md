# AI assistants (MCP)

[← User Guide](README.md)

Bloodlines Creation Kit implements the [Model Context Protocol](https://modelcontextprotocol.io) (MCP), allowing
assistants such as Claude to inspect maps, place and wire up entities, edit dialogues, items, and quests, validate your
mod, and save changes directly into your active mod folder.

## Connecting an assistant

Open **Tools > AI assistants** in the editor to copy the exact configuration for your client:

- **Claude Code:**
  `claude mcp add --scope user bloodlines -- "<path>\bck-app.exe" --mcp`
- **Other MCP clients** (Claude Desktop, Cursor, etc.):

  ```json
  { "mcpServers": { "bloodlines": { "command": "<path>\\bck-app.exe", "args": ["--mcp"] } } }
  ```

No separate server process or API key is needed.

## How it works

- **With the editor open:** The assistant operates directly inside your active window. Changes appear immediately, the
  status bar shows what the assistant is doing, and every action integrates with Undo (<kbd>Ctrl</kbd>+<kbd>Z</kbd>).
- **With the editor closed:** The assistant runs headlessly and can open the GUI on demand via `show_to_user`.
- **Safe writes:** Nothing is written to disk until `save` is called (except `create_item` and `set_mod_order`), and
  all saves go into your mod folder rather than base game files.
- **No fighting over controls:** If you are actively dragging or editing something in the viewport, the assistant waits
  until you finish.
- **Recovery:** Unsaved headless edits are preserved and offered for recovery the next time you open the editor.
- **Disable anytime:** Uncheck the toggle in **Tools > AI assistants** to prevent assistants from attaching to the open
  window.

## Available tools

| Category | Tools |
|---|---|
| General | `get_status`, `choose_mod`, `list_mods`, `set_mod_order`, `check_conflicts`, `check_scripts`, `save`, `undo`, `read_again`, `show_to_user`, `play_map`, `read_game_log` |
| Maps | `list_maps`, `open_map`, `find_objects`, `read_objects`, `add_objects`, `change_objects`, `move_objects`, `copy_objects`, `delete_objects`, `reset_objects`, `connect_objects`, `disconnect_objects`, `check_map`, `measure_space`, `change_view` |
| Viewport & previews | `take_picture` (renders a map camera view, model, or texture along with a list of visible objects) |
| Entity classes | `list_classes`, `describe_class` |
| Models | `import_model`, `change_item_look`, `change_character_look` (FBX, OBJ, glTF), `save_for_blender` |
| Files & search | `list_files`, `read_file`, `edit_file`, `write_file`, `search_game`, `replace_text` |
| Conversations | `read_dialogue`, `change_dialogue` (edit existing or create new dialogues) |
| Images | `look_at_texture`, `import_picture` (PNG, JPG, TGA, BMP for textures, item icons, and posters) |
| Voices | `add_voice` (attach audio with automatic lip sync), `make_lip_sync` |
| Quests | `read_quests` (including all stage triggers), `change_quest` (edit or create quests) |
| Characters | `add_character`, `read_stats`, `change_stats` |
| Items & merchants | `read_items` (including vendor and map placements), `change_item`, `create_item`, `sell_item` |

The server also exposes `bloodlines://guide` (reference documentation on Bloodlines modding conventions),
`bloodlines://file/<path>` for reading game text files, and four built-in prompts (new character, new conversation,
check mod, explain map).

## Developer notes

- `crates/bck-mcp` implements the MCP protocol over stdio, supporting protocol versions `2024-11-05` through
  `2025-11-25` (initialized via `initialize`) as well as `2026-07-28` (per-request version negotiation).
- When launched with `--mcp`, `bck-app` checks `%LOCALAPPDATA%\BloodlinesCreationKit\assistant.txt`. A running editor
  instance writes its localhost port and a random shared secret there so external processes or web pages cannot connect
  without the token.
- Tool implementations live in `crates/bck-ui/src/assistant` and operate on the same `EditorState` as the GUI. Adding a
  tool requires registering it in `tools()` and implementing its handler; arguments are schema-validated before
  dispatch.
- Pass `bck-app --mcp --game <folder>` to target a specific game directory when running headlessly.
