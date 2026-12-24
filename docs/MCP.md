# AI assistants (MCP)

The editor speaks the [Model Context Protocol](https://modelcontextprotocol.io), so an assistant like
Claude can use it: look at maps, place and connect objects, write conversations, change items and
quests, look for mistakes, and save into your mod.

## Connect one

In the editor: **Tools > AI assistants**. It copies what the assistant's program needs:

- **Claude Code**: `claude mcp add --scope user bloodlines -- "<path>\bck-app.exe" --mcp`
- **Others** (Claude Desktop, Cursor...):

  ```json
  { "mcpServers": { "bloodlines": { "command": "<path>\\bck-app.exe", "args": ["--mcp"] } } }
  ```

That is all. There is nothing to start and no key to enter.

## How it works together with you

- **The editor is open**: the assistant works in that window. You see every change at once; the status
  bar says what it is doing. Each of its actions is one step that Undo takes back.
- **The editor is closed**: it works without a window. `show_to_user` opens one.
- It changes nothing on disk before `save`, except for `create_item` and `set_mod_order`. Saves go into
  your mod, never into the game's files.
- While you are moving something, it waits until you are done.
- Work it leaves unsaved without a window is offered to you at the editor's next start.
- To keep assistants out of the window, take away the check mark in **Tools > AI assistants**.

## What it can do

| | |
|---|---|
| Overall | `get_status` `choose_mod` `list_mods` `set_mod_order` `check_conflicts` `check_scripts` `save` `undo` `read_again` `show_to_user` `play_map` `read_game_log` |
| Maps | `list_maps` `open_map` `find_objects` `read_objects` `add_objects` `change_objects` `move_objects` `copy_objects` `delete_objects` `reset_objects` `connect_objects` `disconnect_objects` `check_map` `measure_space` `change_view` |
| Seeing | `take_picture`: the map from anywhere, a model, a texture, with a list of what is where in the picture |
| What there is | `list_classes` `describe_class` |
| Models | `import_model`, `change_item_look`, `change_character_look` (from Blender: FBX, OBJ, glTF), `save_for_blender` |
| Files | `list_files` `read_file` `edit_file` `write_file` `search_game` `replace_text` (in the whole mod at once) |
| Conversations | `read_dialogue` `change_dialogue` (also starts new ones) |
| Pictures | `look_at_texture`, `import_picture` (PNG, JPG, TGA, BMP: a texture, an item's small picture, a poster on a wall) |
| Voices | `add_voice` (a recording for a line, with lip sync) `make_lip_sync` |
| Quests | `read_quests` (with everything that moves a quest on) `change_quest` (also makes new ones) |
| Characters | `add_character` `read_stats` `change_stats` (also makes new ones) |
| Items | `read_items` (with who sells one and where it is) `change_item` `create_item` `sell_item` |

Also: the resource `bloodlines://guide` (how the game's maps, conversations, quests and scripts work),
`bloodlines://file/<path>` for any text file of the game, and four ready-made tasks (prompts): a new
character, a new conversation, check my mod, explain a map.

## For developers

- `crates/bck-mcp` is the protocol: versions 2024-11-05 to 2025-11-25, which begin with `initialize`,
  and 2026-07-28, where every request names its version. Transport: standard input and output.
- `bck-app --mcp` looks for `%LOCALAPPDATA%\BloodlinesCreationKit\assistant.txt`. An open window writes
  its port and a secret there and listens on this computer only. Who does not know the secret, such as
  a web page, gets no answer.
- The tools are in `crates/bck-ui/src/assistant`. They act on the same `EditorState` as the menus. A new
  one is an entry in a `tools()` list and a function; its arguments are checked against its schema first.
- `bck-app --mcp --game <folder>` uses another game folder while no window is open.
