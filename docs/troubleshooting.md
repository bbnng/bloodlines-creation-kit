# When something doesn't work

[← The guide](README.md)

## My change doesn't show up in the game

Go through this list from top to bottom:

1. **Did you save?** The red button at the top right must say **Saved**.
2. **Did your saved game already visit this map?** Then it remembers how the map was. This is the reason most of the
   time. Use **Play** in the editor, or load a save from before you first went there.
3. **Did you change a quest, an item or another data file?** The game reads most of them only when it starts. Close it
   and start it again.
4. **Is your mod switched on?** Look in **Tools > Mods…**.
5. **Is BLSE working?** Open the console in the game with the <kbd>&#96;</kbd> key, type `blse`, and press Enter. It should
   answer with its version and a list of your mods. If nothing happens, install
   [BLSE](https://github.com/bbnng/bloodlines-script-extender/releases) again.
6. **Does another mod change the same thing?** Look in **Tools > Conflicts between mods**.

## All my mods are gone

You have probably installed the Unofficial Patch again. It deletes BLSE and the folder with your mods. Install BLSE again
and copy your mods back into `Bin\loader\blse\mods`. If you have no copy, look in the Recycle Bin.

## My saved game crashes when it loads

The save probably has an item in it from a mod that is no longer there. Switch that mod on again.

## Maps

| Problem | Why, and what to do |
|---|---|
| My lamp gives no light | A normal `light` only works when the map is built. Use a `light_dynamic`. |
| The new person is not there | Look if **Hidden at first** is ticked. If not, it's the saved game: see the first point on this page. |
| Somebody I copied walks away | They go to the places where guests like to be. In **All properties**, set `interesting_place_groups` to `0`. |
| Two people stand in the same spot | That's how the game is made. One of them is hidden until later in the story. |
| It is very dark in the game | The editor can show maps brighter than they are. Add a `light_dynamic` close by. |
| My connection does nothing | Check the names with **Tools > Check map**. The object you tell something needs exactly that name. |

## Conversations and quests

| Problem | Why, and what to do |
|---|---|
| The character doesn't talk to me | Is there something in the **Conversation** row? Is the person friendly or neutral? Enemies don't talk. |
| One of my replies is missing | The game shows only four at a time. Or its **Only if** isn't true right now. |
| They always start with the same line | Add a rule for how the conversation starts: [Conversations](conversations.md#how-a-conversation-starts). |
| The quest doesn't appear in the journal | Something has to move it to stage 1. Look at the quest: does stage 1 say "Nothing in the game moves the quest here"? |
| The mouth doesn't move | The line has a recording without lip sync. Open **Tools > Voices and lip sync** and click **Make lip sync again**. |

## The editor

| Problem | Why, and what to do |
|---|---|
| It can't find the game | Use **File > Choose game folder…** and choose the folder that has `Vampire.exe` in it. |
| The list of objects is empty | The Unofficial Patch's SDK is missing. Copy your mods somewhere safe, run the patch's installer again and choose the SDK, then install BLSE again. |
| I can't import models | The same: the SDK is missing. |
| I don't see something I put into the map | Press **F** to go to it. Look at the eyes in the list on the left, and press <kbd>Alt</kbd>+<kbd>H</kbd>. |
| Mistakes after I changed files by hand | **File > Read everything again** (<kbd>Ctrl</kbd>+<kbd>R</kbd>) |
| Windows warns me when I start it | The program isn't signed yet. Click **More info > Run anyway** if you got it from the [releases page](https://github.com/bbnng/bloodlines-creation-kit/releases). |

## See what the game says

After you have played, open **Tools > Log of the last game**. **Possible problems** shows the errors, and there is a
button that shows only the lines about your mod.

## Start over with one thing

- In a map: right-click the object and choose **Back to the game's version**.
- Everything: **Tools > Show the mod's folder**, and delete the file you don't want anymore. Then choose **File > Read
  everything again**.

## Ask for help

If nothing here helps, [open an issue](https://github.com/bbnng/bloodlines-creation-kit/issues). Tell us what you did,
what you expected, and what happened. A picture helps a lot. If the game crashed, add the file `blse.log` from
`Bin\loader\blse`.
