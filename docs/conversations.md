# Conversations

[← User Guide](README.md)

## Opening or creating a dialogue

- **Edit an existing dialogue:** Select an NPC in a map and click the arrow in the **Conversation** row, or open the
  **Files** tab, filter by **Dialogue**, and search by character name (e.g. `mercurio`).
- **Create a new dialogue:** Select an NPC, click the folder icon in the **Conversation** row, and choose **New
  conversation…**.

![A conversation](images/conversation.png)

White rows are NPC lines; indented grey rows beneath them are player replies. Select any row to edit its text,
conditions, and actions in the right-hand panel.

## Editing lines and replies

| Task | How |
|---|---|
| Add a player reply | Select an NPC line and click **+** next to **The player's replies** |
| Add the NPC's response | Select a player reply and click **Add a line for it** |
| Link a reply to an existing line | Enter that line's number in **Next line** |
| End the conversation after a reply | Leave **Next line** set to `0` |

Bloodlines displays **at most four player replies** at once. You can attach more than four replies to a line as long as
their conditions guarantee that no more than four are valid at the same time.

**Text for a female player** mirrors the default text until you override it. **Text for a Malkavian** applies to player
replies only; leave it blank to use the standard line.

Anything wrapped in `[square brackets]` is treated as an author comment and is hidden in-game.

## List view and tree view

Click **Tree** in the toolbar to inspect the branching structure visually:

![The same conversation as a tree](images/conversation-tree.png)

Drag the connector dot at the end of a reply onto another line to link them, or drag it into empty space to create a
new NPC line.

## Conditions (Only if)

Click **Add…** under **Only if** to restrict when a reply appears. Built-in options cover:

- **Skills and stats** (e.g. Persuasion 4 or higher)
- **Clan** or **gender**
- **Inventory items** or **money**
- **Quest stages**
- **Custom flags** (see [Tracking state](#tracking-state) below)
- **Talked before** checks

## Actions (What happens)

Click **Add…** under **What happens** to trigger effects when a reply is chosen: giving or removing items and money,
advancing quests, opening a merchant window, starting combat, changing the NPC's disposition/mood, adjusting Humanity,
and more. A single reply can run multiple actions.

A couple of engine quirks to keep in mind:

- **Opening a shop:** If the reply links to a next line, the conversation resumes there after the player closes the
  barter screen. If **Next line** is `0`, closing the shop ends the conversation.
- **Mood changes:** An NPC keeps their last mood and posture after the conversation ends. If they only get angry
  temporarily, reset their mood to Neutral on the closing reply.

## Tracking state

You can store persistent flags that carry across the entire playthrough. Under **What happens**, choose **Remember**,
pick a unique variable name (e.g. `Walter_Lied`), and set it to `1`. Anywhere else, check it with **Only if >
Remembered** using the same name.

Prefix your variable names with your mod's name or initials so they don't collide with other mods.

**Count up** and **Count down** work the same way for numeric counters.

## Starting rules

By default, a dialogue opens on its first line. To start on a different line on repeat visits or after a quest update:

1. Select the target NPC line.
2. Click **+** next to **Comes after**.
3. Add a condition under **Only if** (for example, **They have talked before**).

When the player initiates dialogue, the game evaluates these rules from top to bottom and starts at the first match.

## Editing vanilla dialogues

You can add new replies or branches to any vanilla NPC. Your mod only saves the lines you actually modified, so multiple
mods can touch the same dialogue file as long as they don't overwrite the same line numbers.

## Moods and voices

**Mood** sets the NPC's facial expression and animation posture from that line onward. To attach audio and lip sync to
dialogue lines, see [Voices](voices.md).
