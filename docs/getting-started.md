# Getting started

[← User Guide](README.md)

## What you need

- Windows 10 or 11 (64-bit) with a DirectX 12 capable graphics card (virtually any GPU from the last decade).
- *Vampire: The Masquerade - Bloodlines* with the **Unofficial Patch** installed.
- The latest version of **BLSE** (Bloodlines Script Extender), which loads your mods into the game.
  [Download it here](https://github.com/bbnng/bloodlines-script-extender/releases) and copy its `Bin` folder into your
  game directory.
- **Bloodlines SDK** by Psycho-A, a free download from
  [ModDB](https://www.moddb.com/mods/vtmb-unofficial-patch/downloads/bloodlines-sdk) or
  [Planet Vampire](https://planetvampire.freeforums.net/thread/219/bloodlines-sdk). Copy its `SDKBinaries` folder into
  your game directory next to `Vampire.exe`. The editor uses it for entity definitions and custom model imports; you do
  not need to run the SDK tools yourself. If `SDKBinaries` is already present in your game folder (older versions of the
  Unofficial Patch included it), you are already set.

> Install the Unofficial Patch first and BLSE second. Reinstalling the Unofficial Patch wipes the BLSE directory
> **along with any mods inside it**, so keep backups of your mods elsewhere.

## Installing

1. Download the zip archive from the [releases page](https://github.com/bbnng/bloodlines-creation-kit/releases).
2. Extract it anywhere you like.
3. Run `bck-app.exe`.

The editor detects your game installation automatically. If it cannot find it, open **File > Choose game folder…** and
select the directory containing `Vampire.exe`.

## Creating a mod

Click **Start a mod…** on the start page and enter a folder name using lowercase letters, numbers, and underscores (for
example, `my_first_mod`), then click **Make this mod**.

![Giving the mod a name](images/new-mod.png)

Everything you save from this point on goes into that mod folder. Base game files are never touched, so you cannot break
your installation. To switch to a different mod later, click the active mod name in the top-right corner.

## Interface overview

Click **Open a map** and pick a level to open the main workspace:

![The editor with a map open](images/editor.jpg)

1. **Entity list:** Everything in the current map, grouped by type. Click an entry to select it, or click the eye icon
   to hide a category. Switch to the **Files** tab next to it to browse all game assets.
2. **3D viewport:** Click objects directly in the scene to select them.
3. **Inspector:** Properties and settings for whatever is currently selected.
4. **Toolbar:** **Play**, your active mod name, and the **Save** button (which turns red when there are unsaved
   changes).
5. **Status bar:** Context-sensitive keyboard shortcuts that update based on what you are currently doing.

## Navigating in 3D

Viewport controls follow Blender conventions:

| Action | Effect |
|---|---|
| Hold **middle mouse button** + drag | Orbit camera |
| Hold **Shift + middle mouse button** + drag | Pan sideways, up, and down |
| **Scroll wheel** | Zoom in and out |
| Hold **right mouse button** + **W A S D** | Fly through the map (**Q**/**E** for down/up, **Shift** for faster movement) |
| Press **F** | Focus the camera on the current selection |

If you ever lose your bearings, press <kbd>Home</kbd> to reset the view. See **Help > Keyboard and mouse** for the full
shortcut reference.

## Undo and crash recovery

Press <kbd>Ctrl</kbd>+<kbd>Z</kbd> to undo and <kbd>Ctrl</kbd>+<kbd>Y</kbd> to redo, so feel free to experiment.

If the editor or your PC crashes, unsaved work is backed up automatically and offered for recovery the next time you
launch the editor.

## Saving and testing

1. Press <kbd>Ctrl</kbd>+<kbd>S</kbd> to save.
2. Click **Play** (<kbd>F5</kbd>) to launch the game directly into the open map.

**Play** spawns you with a blank test character (no skills, money, or story flags), which is ideal for quick visual and
mechanical checks. To test with a full character, launch the game normally and load a save.

> **Important:** Save files cache the state of every map you have already visited, so new or moved objects **will not
> appear** in an existing save for that map. To see map edits, use **Play**, load a save from before you first entered
> the area, or run `map <name>` in the console (for example, `map sm_diner_1`).

Next: **[Your first mod →](first-mod.md)**
