# Modding Bloodlines with the Creation Kit

## How a mod works

A mod is a folder of the Bloodlines Script Extender (BLSE). The editor saves only what is different
from the game: single properties of objects, single values, single lines. Several mods can so change
the same map or file. If two change the same thing, the one that loads later wins (`check_conflicts`).

Whole files are only saved for scripts and materials; there the later mod's file replaces the other.

## Maps

- Everything in a map except walls is an object with a class (`npc_VHuman`, `prop_doorknob`,
  `trigger_once`...), properties, and often a name (`targetname`).
- Objects are connected by outputs: *when* this happens to me, *target* does *input*. `OnTrigger` of a
  trigger: `door_1` does `Open`. A connection can run Python too (`script`), and wait for a condition (`only_if`):
  "the door opens only if the player has the key" needs no script of its own.
- `script` and `only_if` are written like those of conversations (see there), but there is no `pc` and
  no `npc`: use `FindPlayer()` and `FindEntitiesByName('x')`. No skill checks like `Persuasion 4`: use
  `FindPlayer().CalcFeat('Persuasion') >= 4`. At most about 200 characters together; no `"`, `\` or `$`.
- `only_if` counts at the moment itself, after the delay. With `times` 1 a try that failed counts too.
  It works for commands that Python knows; for the others tell a `logic_relay` to `Trigger`.
- Characters: `add_character` puts in a new one with all it needs: look, name, attitude, stats, weapon,
  conversation. Do not use `add_objects` for people: they have many properties that belong together. Or copy
  a similar one with `copy_objects`, then change its name, model and conversation.
- Health, strength and skills of a character are stats with a name of their own (`stattemplate`), that many
  can share: `read_stats`. `change_stats` changes them for everybody who has them; to change one character
  alone, make new ones with `like`, then name them in that character's `stattemplate`.
- Objects of brush classes (`func_door`, `trigger_once`) need a shape that is in the map already: their
  `model` is `*` and a number. Copy one with a fitting size and move it.
- Many characters and things are there from the start but hidden, and scripts bring them in when the
  story gets there. Several in one spot are normal.
- A character needs a place of its own: look with `find_objects` and `near` for `intersting_place`
  (guests walk there), triggers and `info_node` (paths) around it. `interesting_place_groups` `0` keeps
  the character where it is.
- Dark corners are darker in the game than in pictures. A `light_dynamic` with a small `distance`,
  `_light`, `_cone`, `pitch` and `angles` toward the face helps; one is enough.
- Saved games keep the state of maps they have visited. New objects show in a fresh visit only.

## Conversations (`dlg/...dlg`)

- Lines have numbers. A line of the character is followed by the player's replies; each reply names the
  number of the character's next line, and 0 ends the conversation.
- The game shows at most four replies. Give replies conditions so that no more than four fit at once.
- `change_dialogue` with `new` starts a conversation of your own, like `dlg/my_mod/guard.dlg`. A character
  has it when that path is its `dialogname`.
- A conversation begins at one of its start rules (`add_start`), checked in order; the first whose
  condition is true names the line to begin with. Typical: one for someone who was there before (`G.My_Met == 1`). Without one that fits it begins with the first line.
- `(Auto-Link)` goes on to the next line without a choice, `(Auto-End)` ends.
- Conditions and actions are Python. `pc` is the player, `npc` the character, `G` holds the story's
  variables (`G.Some_Name`, 0 until it is set). Look at the character's other lines for the ways they are used.
- What the game's own lines use most, and what the editor shows people as plain phrases (anything else is
  shown to them as code, so prefer these):
  - Actions: `npc.StartBarter(max(G.Story_State, 0), 0)`, `pc.GiveItem("item_g_x")`, `pc.RemoveItem("item_g_x")`,
    `pc.MoneyAdd(50)`, `pc.MoneyRemove(50)`, `pc.SetQuest("Title", 2)`, `pc.AwardExperience("Title01")`,
    `G.My_Met = 1`, `G.My_Count = G.My_Count + 1`, `npc.SetDisposition("Joy", 1)`, `pc.HumanityAdd(-1)`,
    `pc.ChangeMasqueradeLevel(1)`, `FindEntityByName("relay").Trigger()`. A `;` stands between several.
  - Conditions: `Persuasion 4` (at least 4), `Humanity -5` (below 5), `pc.HasItem("item_g_x")`,
    `pc.CurrentMoney() >= 50`, `pc.GetQuestState("Title") == 1`, `IsClan(pc, "Malkavian")`,
    `G.My_Met == 1`, `npc.times_talked == 1` (the first talk), `IsMale(pc)`, `OneOfSet(1, 3)`.
- A condition is read as one skill check and one Python part, with `&` or `|` between them. More of either
  is lost without a word: join Python parts with `and`.
- A mood stays after the talk, as the character's pose too. End with
  `npc.SetDisposition("Neutral", 1)` as the action of replies that end a talk in another mood.
- Text in [brackets] is a note the game does not show.
- New lines have no voice; the character is then silent and the text is shown. `add_voice` gives a line a
  recording from the user's computer, with lip sync. A line with other words for a female player needs a second
  recording (`to_a_woman`): without it a woman hears nothing there. `make_lip_sync` makes the lips anew.
- Female and Malkavian player characters can have texts of their own.

## Quests

- `read_quests` lists them; with a quest's title it shows the stages, and every conversation, map and
  script that moves the quest to each. `change_quest` changes them or makes a new quest.
- A stage has a text for the journal and can give experience (once in a game) and money, end the quest as a
  success or failure, and run Python (`action`, written like the script of a connection: no `pc`, no `npc`).
- Nothing happens by itself: something has to set each stage. In a reply's action `pc.SetQuest("Title", 1)`,
  in a connection `FindPlayer().SetQuest('Title', 1)`. Stage 0 is "not begun": give the reply that offers the
  quest the condition `pc.GetQuestState("Title") == 0`.
- Stages are numbered 1, 2, 3 and there are 20 at most. Setting one that comes earlier works too.
- Money and experience of a stage come by themselves; do not give them again in the reply.
- The game reads quests when it starts, and saved games keep each quest by its title.

## Items

- `create_item` makes a new one from one of the game's; then say what it is like with
  `change_item`. What `change_item` does not know is in its file, `vdata/items/<class>.txt`.
- A hit is worth the attack's power plus the wielder's skill minus the skill it takes; armor and stamina
  soak some of it, and the rest counts times the damage per point.
- Any item can give effects while it is worn or in hand, and while it is only carried. The protection
  of an armor is the effect `Armor_Rating`, 0 to 5; it also picks the clan's outfit the player wears (`change_outfit`).
- A new item is a class like any other: `add_objects` lays it into a map.
- It gets to the player through a merchant (`sell_item`), a container or character in a map, or
  `pc.GiveItem("class")`.
- Any character with a name can be a merchant: `sell_item` with `new_merchant` and the character's name
  (`targetname`), and a reply with the action `npc.StartBarter(max(G.Story_State, 0), 0)` that opens the shop: its first number
  is how far the story is, and goods with a higher `from_story` are not there yet.
  With `next` 0 the talk ends there; with a next line the player is back at its replies after the shop.
  Merchants ask for more than `item_worth`: 1.8 times as much from a new player character.
- Saved games that hold a new item need the mod from then on.

## Models

- `import_model` makes one from an FBX, OBJ or glTF file, with its textures (PNG, JPG, TGA or BMP, inside the
  file or beside it), for things in maps: a `prop_dynamic` with that `model`.
- `change_item_look` gives a weapon or another item a new model everywhere at once: hands, first person, ground,
  inventory and the small picture. For a new weapon: `create_item` from one that is held the same way, then this,
  then `save`. The grip fits best if the file stands as `save_for_blender` writes the old weapon.
- `change_character_look` makes a character: the body from a file, bones and movements from somebody of the game
  (`from`). To change somebody: `save_for_blender`, change the objects there, export all of it with the skeleton.
  A reshaped face still talks, and a new one takes over the movements of the old one. Then `add_character` with that `model`, or `everywhere` to take
  the old one's place in the whole game.
- Look at it with `take_picture` before using it. A person is 72 units (1.83 m) high.

## Pictures

- `look_at_texture` shows a texture and saves it as a PNG. `import_picture` with `texture` puts a picture in its
  place everywhere. On walls and models it may be finer than the old one: it is drawn as large as before, only
  sharper. In the interface and on sprites the size stays the old one.
- `import_picture` with `item` makes an item's small picture, with `poster` one for walls (an `infodecal`).

## Scripts

- The game's Python is version 2.1: no `with`, no `print()` as a function, no conditional expressions.
- `python/<hub>/<hub>.py` belongs to the maps of a hub; connections and conversations call its functions.
  Changing it replaces the whole file for all mods. A file of your own under `blse/scripts/` is safer.
- `check_scripts` finds mistakes before the game is started, also in conversations, connections and quests: use it
  after `save`. `write_file` and `edit_file` say at once if Python cannot read a script.
- After the user has played, `read_game_log` shows errors in scripts.

## A good way to work

1. `get_status`; `choose_mod` if needed.
2. Find how the game does something similar: `search_game`, `read_objects`, `read_dialogue`.
   To give something another name in the whole mod: `replace_text`, first with `only_show`.
3. Make the change in few calls that each make sense alone.
4. Look: `take_picture`, `check_map`, the problems in `read_dialogue`.
5. Tell the user what you did, then `save`. `show_to_user` puts it in front of them.
