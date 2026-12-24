# Troubleshooting

[← User Guide](README.md)

## My changes don't show up in-game

Check these in order:

1. **Did you save?** The toolbar button in the top right should read **Saved** rather than showing red.
2. **Did your save already visit this map?** Save files cache visited maps, which is the most common cause of missing
   edits. Use **Play** in the editor, load a save from before you first entered the area, or run `map <name>` in the
   console.
3. **Did you edit a quest, item, or `vdata` file?** Most data tables are only read on game launch. Restart the game to
   pick up changes.
4. **Is your mod enabled?** Check **Tools > Mods…**.
5. **Is BLSE loaded?** Open the in-game console (<kbd>&#96;</kbd>), type `blse`, and press Enter. It should print its
   version and active mods. If nothing happens, reinstall
   [BLSE](https://github.com/bbnng/bloodlines-script-extender/releases).
6. **Is another mod overriding it?** Check **Tools > Conflicts between mods** and verify load order.

## All my mods disappeared

This usually happens after reinstalling the Unofficial Patch, which wipes BLSE and its `mods` directory. Reinstall BLSE
and restore your mods into `Bin\loader\blse\mods` from a backup (or check the Windows Recycle Bin if you didn't back
them up).

## My save crashes on load

The save likely references a custom item from a mod that was disabled or removed. Re-enable that mod before loading the
save.

## Maps

| Issue | Cause and fix |
|---|---|
| Added lamp emits no light | Static `light` entities only affect compiled maps. Use `light_dynamic` instead. |
| Placed NPC isn't visible in-game | Check if **Hidden at first** is checked. Otherwise, your save likely cached the map (see above). |
| Duplicated NPC wanders off | They are using nearby ambient `interesting_place` markers. In **All properties**, set `interesting_place_groups` to `0`. |
| Two NPCs standing on the exact same spot | Normal in vanilla maps; one is hidden until a later story stage. |
| Area is much darker in-game than in the editor | The viewport renders brighter than the in-game lighting. Place a small `light_dynamic` nearby. |
| Connection never fires | Run **Tools > Check map** to verify entity names. Target names must match exactly. |

## Conversations and quests

| Issue | Cause and fix |
|---|---|
| NPC won't talk to the player | Verify a file is assigned in the **Conversation** row and that the NPC isn't set to hostile. |
| A player reply is missing | The game displays at most four replies at once, or the reply's **Only if** condition evaluated to false. |
| NPC always starts with the same greeting | Add a start rule for later lines: [Conversations](conversations.md#starting-rules). |
| Quest never appears in the journal | Something must set stage 1. Check the quest editor to see if stage 1 says "Nothing in the game moves the quest here". |
| Character's mouth doesn't move during voice lines | The recording is missing lip-sync data. Open **Tools > Voices and lip sync** and click **Make lip sync again**. |

## Editor issues

| Issue | Cause and fix |
|---|---|
| Editor can't find the game | Use **File > Choose game folder…** and point it to the folder containing `Vampire.exe`. |
| Entity list is empty or shows raw names | The Bloodlines SDK (`SDKBinaries`) is missing. See [Getting started](getting-started.md#what-you-need). |
| Can't import custom models | Same cause: the Bloodlines SDK is missing. |
| Can't find an object I placed | Select it in the entity list and press **F** to focus it. Check category eye icons and press <kbd>Alt</kbd>+<kbd>H</kbd> to unhide everything. |
| Editor is out of sync after external file edits | Run **File > Read everything again** (<kbd>Ctrl</kbd>+<kbd>R</kbd>). |
| Windows SmartScreen warning on launch | The binary is unsigned. Click **More info > Run anyway** if you downloaded it from the official [releases page](https://github.com/bbnng/bloodlines-creation-kit/releases). |

## Checking the game log

After playing, open **Tools > Log of the last game** to inspect runtime errors. Use **Possible problems** to filter to
errors, and toggle the mod filter to isolate lines related to your mod.

## Reverting changes

- **Single map entity:** Right-click it and choose **Back to the game's version**.
- **An entire file:** Open **Tools > Show the mod's folder**, delete the unwanted file, then run **File > Read everything
  again**.

## Reporting a bug

If you are still stuck, [open an issue](https://github.com/bbnng/bloodlines-creation-kit/issues) describing what you
did, what you expected, and what happened instead. Screenshots help a lot. If the game crashed, attach `blse.log` from
`Bin\loader\blse`.
