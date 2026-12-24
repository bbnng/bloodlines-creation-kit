# Getting started

[← The guide](README.md)

## What you need

- Windows 10 or 11 (64-bit), and a graphics card that supports DirectX 12. Nearly every card of the last ten years does.
- The game, with the **Unofficial Patch** installed.
- **BLSE** (Bloodlines Script Extender), the newest version. The game needs it to load what you make.
  [Download it here](https://github.com/bbnng/bloodlines-script-extender/releases), and copy its `Bin` folder into the
  game's folder.
- **The Bloodlines SDK**, a free download by Psycho-A. Get it from [ModDB](https://www.moddb.com/mods/vtmb-unofficial-patch/downloads/bloodlines-sdk)
  or [Planet Vampire](https://planetvampire.freeforums.net/thread/219/bloodlines-sdk), and copy its folder
  `SDKBinaries` into the game's folder, next to `Vampire.exe`. The editor takes the list of all objects from it, and it
  needs it for your own models. You don't have to start the SDK yourself. If there already is a folder with this name,
  you have it: older versions of the Unofficial Patch came with it.

> Install the Unofficial Patch first and BLSE second. If you ever install the patch again, install BLSE again too:
> the patch deletes it, **together with your mods**. Keep a copy of your mods somewhere else.

## Installing

1. Download the zip from the [releases page](https://github.com/bbnng/bloodlines-creation-kit/releases).
2. Extract it anywhere you like.
3. Start `bck-app.exe`.

The editor looks for the game by itself. If it can't find it, use **File > Choose game folder…** and choose the folder
that has `Vampire.exe` in it.

## Start a mod

Click **Start a mod…** on the start page and type a name. Use small letters, numbers and `_`, for example
`my_first_mod`. Then click **Make this mod**.

![Giving the mod a name](images/new-mod.png)

From now on, everything you save goes into this mod. The game's own files never change, so you can't break the game. To
work on another mod, click its name at the top right.

## The window

Click **Open a map** and choose one. This is what you see:

![The editor with a map open](images/editor.jpg)

1. **The list** of everything in the map, sorted by kind. Click something to select it. The eye hides a whole group.
   The **Files** tab next to it shows all files of the game.
2. **The 3D view.** Click something to select it here.
3. **The details** of whatever you selected. This is where you change it.
4. **Play**, your mod's name, and the **Save** button. It turns red when you have something to save.
5. **The keys** that are useful right now. This line changes with what you are doing.

## Moving around in 3D

It works as in Blender:

| Do this | To |
|---|---|
| Hold the **middle mouse button** and move | look around |
| Hold **Shift** and the middle button | slide sideways, up and down |
| Turn the **wheel** | go closer or farther away |
| Hold the **right mouse button** and press **W A S D** | fly like in a game. **Q** and **E** go down and up, **Shift** is faster |
| Press **F** | jump to what you selected |

If you get lost, press <kbd>Home</kbd>. All keys are in **Help > Keyboard and mouse**.

## Undo

<kbd>Ctrl</kbd>+<kbd>Z</kbd> takes back the last thing you did, and <kbd>Ctrl</kbd>+<kbd>Y</kbd> does it again. So
just try things.

If the editor or the computer crashes, your unsaved work isn't lost. The editor offers it to you the next time you
start it.

## Save and try it

1. Press <kbd>Ctrl</kbd>+<kbd>S</kbd> to save.
2. Click **Play** (<kbd>F5</kbd>). The game starts right in the map you have open.

**Play** starts you with an empty character: no skills, no money, and nothing in the story has happened yet. That is
good for a quick look. To test with your real character, start the game as usual and load a save.

> **The most important thing to know:** a saved game remembers every map you have already visited. New things in such a
> map **don't show up** in that save. To see them, use **Play**, load a save from before you first went there, or type
> `map` and the map's name in the console, for example `map sm_diner_1`.

Next: **[Your first mod →](first-mod.md)**
