# User Guide

Bloodlines Creation Kit is a modding editor for *Vampire: The Masquerade - Bloodlines*. No programming experience is
required. If you are new to modding the game, read the first two pages in order; after that, jump directly to whichever
topic you need.

![The start page of the editor](images/start-page.png)

## Start here

1. **[Getting started](getting-started.md)**: installation, interface overview, saving, and testing changes in-game.
2. **[Your first mod](first-mod.md)**: a complete walkthrough building a small quest in the Surfside Diner (about 30
   minutes).

## Topic guides

| I want to... | Guide |
|---|---|
| Move objects in a map, place new ones, or wire up doors, triggers, and lights | [Maps](maps.md) |
| Edit dialogue lines, player choices, and branching conversations | [Conversations](conversations.md) |
| Create or edit quests and journal stages | [Quests](quests.md) |
| Tweak weapons, create new items, or edit merchant inventories | [Items and merchants](items.md) |
| Add NPCs, edit character stats, or customize player outfits | [Characters](characters.md) |
| Import custom 3D models from Blender | [Your own models](models.md) |
| Add posters or replace game textures | [Your own pictures](pictures.md) |
| Record custom voice lines with automatic lip sync | [Voices](voices.md) |
| Edit `vdata` files or write Python scripts | [Data files and scripts](scripts.md) |
| Package and publish a mod | [Sharing your mod](sharing.md) |
| Fix common issues and errors | [Troubleshooting](troubleshooting.md) |

You can also connect an AI assistant to work alongside you in the editor: [AI assistants (MCP)](MCP.md).

## Glossary

| Term | Meaning |
|---|---|
| **Mod** | A standalone folder containing your changes. Disabling it restores the base game. |
| **Map** | A single level or interior (such as a hub street or the diner), separated by loading screens in-game. |
| **Object** | Any entity placed inside a map other than static walls and floors: NPCs, furniture, lamps, triggers, sounds, and items. |
| **Connection** | An event link between entities ("when this happens, trigger that"). For example, picking up an item can advance a quest stage. |
| **Stage** | One step of a quest, with its own journal entry and optional rewards. |
| **BLSE** | Bloodlines Script Extender, the loader that applies your mods to the game at runtime. |
| **Console** | The in-game command prompt, opened with <kbd>&#96;</kbd> (left of <kbd>1</kbd> on most keyboards). |
