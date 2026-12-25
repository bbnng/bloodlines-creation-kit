# Maps

[← User Guide](README.md)

Open a map with <kbd>Ctrl</kbd>+<kbd>O</kbd>. You can filter by display name (`diner`) or map filename (`sm_diner_1`).

## What you can edit

You can place, move, duplicate, modify, and delete any **entity** in a map: NPCs, furniture, props, doors, lights,
sounds, items, and decals.

**Level geometry** (walls, floors, and ceilings) is baked into the `.bsp` file and cannot be reshaped here. You can
still replace their [textures](pictures.md) or place props in front of them.

## Selection

- **Click** an object in the 3D viewport or the entity list to select it. Clicking again at the same spot cycles to the
  object behind it.
- **Shift+click** adds to the selection, or drag a marquee box to select multiple objects.
- **Edit > Select all of this class** (<kbd>Shift</kbd>+<kbd>G</kbd>) selects every entity of the same class.
- **H** hides the current selection and **Alt+H** unhides everything. This only affects the editor viewport, not the
  game.

## Moving and rotating

| Shortcut | Action |
|---|---|
| **G** | Move with the mouse (click to confirm, Esc to cancel) |
| **R** | Rotate the selection |
| **X**, **Y**, or **Z** | Lock the active move or rotate to a single axis |
| **Number** + Enter | Apply an exact offset or angle (e.g. `R`, `90`, Enter rotates 90 degrees) |
| <kbd>End</kbd> | Snap the selection down to the floor |
| <kbd>Shift</kbd>+<kbd>D</kbd> | Duplicate the selection |
| **X** or <kbd>Delete</kbd> | Delete the selection |

You can also drag the gizmo arrows and rings directly. Grid snapping is on by default: the current step size is shown in
the top-left corner of the viewport, **[** and **]** adjust it, and <kbd>Shift</kbd>+<kbd>Tab</kbd> toggles snapping on
or off.

For scale reference, 1 unit is roughly 1 inch (2.5 cm), and a standard human NPC is 72 units tall.

## Placing objects

- **NPCs:** Press <kbd>Shift</kbd>+<kbd>C</kbd>. See [Characters](characters.md).
- **Items:** Open the item in **Tools > Items** and click **Place in map**.
- **Props and furniture:** Switch to the **Files** tab on the left, filter by **Models**, search for a prop (e.g.
  `chair`), select it, and click **Place in map** on the right.
- **All other entities:** Press <kbd>Shift</kbd>+<kbd>A</kbd> to browse every entity class with descriptions.

Newly placed objects appear where the center of the 3D viewport is aimed, so point the camera at the target spot first.

> Often the fastest way to set up a working door, lamp, or interactive prop is to **copy** an existing one. Select it,
> press <kbd>Ctrl</kbd>+<kbd>C</kbd>, switch to your target map, and press <kbd>Ctrl</kbd>+<kbd>V</kbd>. Copying works
> across different maps as well.

## Connections

Connections wire up entity events ("when this happens, trigger that") without requiring Python scripts.

Select an entity and click **+** next to **Connections** in the right-hand panel:

![A connection](images/connection.png)

| Field | Purpose |
|---|---|
| **Output event** | The event on this entity that fires the connection (opened, killed, picked up, etc.). Click for a list. |
| **Conditions** | Optional condition, such as requiring a specific item or quest stage. |
| **Target entity** | The `targetname` of the entity to trigger. |
| **Target input** | The input to send to that entity (Open, Lock, PlaySound, Kill, etc.). Click for a list. |
| **Delay (sec)** | Delay before firing (`0` for immediate). |
| **Additional actions** | Side effects not tied to a target entity, such as advancing a quest, giving money, or removing an item. |
| **Fire once only** | Fire once, then never trigger again. |

You need either a target entity or an entry under **Additional actions** (or both).

Common examples:

| Goal | Trigger (**Output event**) | Action |
|---|---|---|
| Open a door when a guard dies | Guard: **When killed** | Target the door with **Open** |
| Play a sound when entering a room | Trigger volume: **When entered** | Target the sound with **PlaySound** |
| Advance a quest when picking up a note | Note item: **When picked up** | Additional actions: **Set quest stage** |

Before other entities can target an object, give it a **Name** at the top of the inspector.

The **Triggered by** list shows every entity that currently sends a connection to the selected object. Click any entry to
jump straight to it.

### Triggers

A trigger is an invisible volume that fires when the player or an NPC enters it. Because brush shapes are baked into the
`.bsp`, you cannot draw a brand-new trigger shape from scratch; instead, duplicate an existing trigger of roughly the
right size and move it into place.

Enable **View > Triggers and invisible walls** to make them visible in the viewport.

## Lighting

Static map lighting is pre-baked into the level geometry. Moving or adding a standard `light` entity has **no visible
effect in-game**. Use `light_dynamic` instead. Keep dynamic lights sparse, since too many in one area can hurt frame
rate.

## Dormant and hidden entities

Many NPCs and props exist in a map from the start but remain hidden until a story trigger enables them, which is why you
may see overlapping NPCs or late-game enemies in the viewport. Check **Start hidden** in the inspector to see whether
an entity starts disabled.

## Validating and resetting

Run **Tools > Check map** (<kbd>Ctrl</kbd>+<kbd>K</kbd>) to scan for broken target names, invalid inputs, and missing
assets. Vanilla maps have some pre-existing warnings, so click **Mod only** to filter down to your own edits.

To revert any vanilla entity to its original state, right-click it and select **Revert to vanilla**.
