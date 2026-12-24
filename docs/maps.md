# Maps

[← The guide](README.md)

Open a map with <kbd>Ctrl</kbd>+<kbd>O</kbd>. You can search by its real name ("diner") or by its file name
("sm_diner_1").

## What you can change, and what you can't

You can add, move, copy, change and delete every **object**: people, furniture, doors, sounds, lamps, items, posters.

You can't change the **walls and floors** themselves. They are built into the map. You can change their
[textures](pictures.md), though, and you can put objects in front of them.

## Selecting

- **Click** something in the 3D view or in the list. If something else is in the way, click again: the second click takes
  what is behind it.
- **Shift+click** adds to what you have selected. Dragging a box selects everything in it.
- **Edit > Select all of this class** (<kbd>Shift</kbd>+<kbd>G</kbd>) selects everything of the same kind.
- **H** hides what you selected, and **Alt+H** brings back everything that is hidden. This is only for you. In the game,
  nothing is hidden.

## Moving and turning

| Key | What it does |
|---|---|
| **G** | Move with the mouse. Click when it's right, or press Esc to put it back. |
| **R** | Turn it |
| **X**, **Y** or **Z** after that | Only in this direction |
| A **number** after that | Exactly this far. `R`, `90`, Enter is a quarter turn |
| <kbd>End</kbd> | Drop it onto the floor |
| <kbd>Shift</kbd>+<kbd>D</kbd> | Make a copy next to it |
| **X** or <kbd>Delete</kbd> | Delete it |

You can also drag the colored arrows and rings. They move in small steps. The number at the top left of the 3D view is
the size of a step, and **[** and **]** change it. <kbd>Shift</kbd>+<kbd>Tab</kbd> turns the steps off.

One unit is about 2.5 cm, or one inch. A person is 72 units tall.

## Adding things

- **A person**: <kbd>Shift</kbd>+<kbd>C</kbd>. See [Characters](characters.md).
- **An item**: open it in **Tools > Items** and click **Put into the map**.
- **Furniture and other models**: open the **Files** tab on the left, choose **Models**, and search, for example `chair`.
  Click one and then **Place in map** on the right.
- **Everything else**: <kbd>Shift</kbd>+<kbd>A</kbd>. The list explains what each object does.

New things appear where the middle of the 3D view points, so look at the place first.

> The easiest way to get something that works is to **copy** it. Find a lamp, a door or a radio that does what you want,
> press <kbd>Ctrl</kbd>+<kbd>C</kbd>, open your map, and press <kbd>Ctrl</kbd>+<kbd>V</kbd>. This works between maps too.

## Connections: when this happens, do that

Connections make a map come alive. Every object can tell other objects what to do.

Select an object and click the **+** next to **Connections** on the right:

![A connection](images/connection.png)

| Field | What to put there |
|---|---|
| **When** | What has to happen to this object. Click the field for a list: when it's opened, when it dies, when the player picks it up… |
| **Only if** | A condition, if you need one: only if the player has a key, only if a quest is at this stage |
| **Tell this object** | The name of the object that should do something |
| **To do this** | What it should do: open, lock, play its sound, disappear… Click for a list |
| **After seconds** | How long to wait. 0 is right away |
| **What else happens** | Things that aren't about an object: move a quest on, give money, take an item |
| **Only the first time** | It happens once and never again |

You need either an object to tell, or something under **What else happens**. You can have both.

Some examples:

| I want | When | Then |
|---|---|---|
| A door opens when a guard dies | Select the guard: **When it dies** | Tell the door to **Open** |
| A sound plays when the player walks into a room | Select a trigger: **When someone walks in** | Tell the sound to **PlaySound** |
| Finding a letter moves the quest on | Select the letter: **When the player picks it up** | What else happens: **Move a quest on** |

An object needs a **name** before others can tell it something. You can type one at the top right.

Under **Set off by** you see which other objects do something to this one. Click one to go there.

### Triggers

A trigger is an invisible area that notices when somebody walks in. The game can only use shapes that are already in the
map, so you can't draw a new one. Copy a trigger of about the right size and move it to your place.

To see them, switch on **View > Triggers and invisible walls**.

## Light

The light in a map was calculated once and is now part of the walls. If you move or add a normal `light`, **nothing
changes in the game**. Add a `light_dynamic` instead. It works right away. Use only a few of them, because each one costs
speed.

## Things that are there, but not in the game

Many people and objects are in a map from the start but stay hidden until the story needs them. That is why you
sometimes see two people in the same spot, or thugs in a diner. Look for **Hidden at first** on the right.

## Check the map

**Tools > Check map** (<kbd>Ctrl</kbd>+<kbd>K</kbd>) looks for mistakes: connections to names that don't exist, missing
files, and so on. The game's own maps have some too. Click **From mods** to see only yours.

If you made a mess of an object from the game, right-click it and choose **Back to the game's version**.
