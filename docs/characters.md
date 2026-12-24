# Characters

[← User Guide](README.md)

## Placing an NPC

1. Aim the 3D viewport at the spot where the character should stand.
2. Press <kbd>Shift</kbd>+<kbd>C</kbd>, pick a character model, and click **Use this one**.
3. Position them with **G** and rotate them with **R**.

If you want a character similar to an existing NPC, you can also select that NPC and press <kbd>Shift</kbd>+<kbd>D</kbd>
to duplicate them.

## Character settings

Selecting an NPC opens their main settings in the right-hand panel:

![A character and their settings](images/editor.jpg)

| Setting | Description |
|---|---|
| **Name** | Internal `targetname` referenced by dialogues and connections (not shown to players). |
| **Look** | Character model. Use **Own model…** to import a custom character mesh. |
| **Kind** | Behavior archetype (fighter, police, vampire, pedestrian, etc.). |
| **To the player** | Friendly, neutral, or hostile. Hostile NPCs attack on sight. |
| **Sees a crime** | Reaction when the player commits a crime nearby: ignore, flee, or attack. |
| **Sees a Discipline** | Reaction when the player uses Disciplines in front of them. |
| **Stats** | Health, attributes, and combat skills (see below). |
| **Weapon** | Equipped weapon. |
| **Conversation** | Assigned dialogue file. See [Conversations](conversations.md). |
| **Shop** | Turns the NPC into a merchant. See [Items and merchants](items.md#turning-an-npc-into-a-merchant). |
| **Cannot be killed** | Marks the NPC essential, useful for quest-givers. |
| **Hidden at first** | Keeps the NPC disabled until a connection or script spawns them. |

Click **All properties** to view and edit the full list of raw engine keyvalues.

> Give new NPCs their own standing space. Placing one on top of a bar patron's patrol path or seat marker will cause
> NPCs to clip into or block each other.

## Character stats

Many NPCs share a common stat template (for example, all street bums share the `Bum` template). Open **Tools > Stats of
characters** (<kbd>Ctrl</kbd>+<kbd>T</kbd>) to browse and edit them.

![Stats](images/stats.png)

Greyed-out values are defaults. The right-hand panel shows every NPC using the selected template so you can see who else
will be affected before modifying a stat.

To tweak a **single NPC** without affecting anyone else, select them in the map and click **Own stats…** in the
inspector to create a dedicated copy of their template.

## Player outfits

Open **Tools > Player's outfits** (<kbd>Ctrl</kbd>+<kbd>U</kbd>) to customize player character models for each clan,
gender, and armor tier.

![Outfits](images/outfits.png)

- **Choose…** assigns any existing character model from the game.
- **Own model…** imports a custom character mesh. See [Your own models](models.md#characters).
- **Wear it with every armor** overrides all armor tiers with this single model.
- **First-person hands** sets the viewmodel hands for each clan.

In an existing save, outfit changes take effect as soon as the player equips or unequips armor.
