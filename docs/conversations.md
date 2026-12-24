# Conversations

[← The guide](README.md)

## Open or start one

- **Change one of the game's**: select the character in a map and click the arrow in the **Conversation** row. Or open
  the **Files** tab, choose **Dialogue**, and search for the name, for example `mercurio`.
- **Start a new one**: select a character, click the folder in the **Conversation** row, then **New conversation…**.

![A conversation](images/conversation.png)

White lines are what the character says. The grey lines under them are what the player can answer. Click a line, and
change it on the right.

## Writing

| To… | Do this |
|---|---|
| add an answer for the player | Click the character's line, then the **+** next to **The player's replies** |
| let the character say something back | Click the reply, then **Add a line for it** |
| lead a reply to a line that exists already | Type that line's number into **Next line** |
| end the conversation after a reply | Leave **Next line** at 0 |

The game shows **four replies at most** at a time. You can write more, as long as conditions make sure that no more than
four fit at once.

**Text for a female player** is used if the player is a woman. It follows the first text by itself until you change it.
**Text for a Malkavian** is for replies only. Leave it empty if Malkavians should see the normal text.

Text in [square brackets] is a note to yourself. The game doesn't show it.

## List and tree

Click **Tree** at the top to see how everything hangs together:

![The same conversation as a tree](images/conversation-tree.png)

Drag the dot at the end of a reply to another line to lead it there. Drag it into the empty space, and you get a new line.

## Only if: show a reply only sometimes

Choose **Add…** under **Only if**. You can ask for:

- a **skill**, for example Persuasion 4 or more
- the player's **clan**, or whether they are a man or a woman
- an **item** or enough **money**
- the stage of a **quest**
- something the game should **remember** (see below)
- whether they have **talked before**

## What happens

Choose **Add…** under **What happens** to make a reply do something: give or take an item or money, move a quest on, open
the character's shop, start a fight, change the character's mood, give or take Humanity, and more. A reply can do several
things.

A few tips:

- **Open their shop**: if the reply has a next line, the player comes back to the conversation after shopping. Without
  one, the conversation ends with the shop.
- **Change their mood**: the character stays in this mood after the conversation. If you made them angry only for a
  moment, set them back to neutral in the last reply.

## Remembering things

The game can remember what the player did, even hours later. Under **What happens**, choose **Remember** and give it a
name, for example `Walter_Lied`, and the value 1. Anywhere else, use **Only if > Remembered** with the same name.

Put something from your mod's name in front, so that two mods don't use the same name by accident.

**Count up** and **Count down** work the same way, for things you want to count.

## How a conversation starts

Normally it starts with the first line. If the character should say something else the second time, or after a quest:

1. Click the line it should start with.
2. Click the **+** next to **Comes after**.
3. Choose when under **Only if**, for example **They have talked before**.

The game checks these rules from top to bottom and takes the first one that is true.

## Someone who already talks

You can add your own replies to anyone in the game. Your mod saves only the lines you changed. Other mods can change the
same conversation, as long as they don't change the same lines.

## Moods and voices

**Mood** changes the face and the gestures of the character from this line on. To give a line a voice, see
[Voices](voices.md).
