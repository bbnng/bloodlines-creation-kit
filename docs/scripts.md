# Data files and scripts

[← The guide](README.md)

Most mods don't need this page. It is for changing something that has no window of its own, and for people who want to
write code.

## Find anything

**Tools > Search and replace** (<kbd>Ctrl</kbd>+<kbd>F</kbd>) looks through every map, conversation, data file and script
at once.

![Everything about Mercurio](images/search.png)

Click a result to go there. This is the best way to learn how the game does something: search for it and look.

**Replace…** changes a word everywhere in your mod, for example when you want to give something another name. It shows you
every place before it changes anything.

## Data files

The **Files** tab on the left has all files of the game. Double-click one to open it.

Files in `vdata` hold numbers and names: clans, Disciplines, loot, difficulty, and much more. They open as a list of
values, and you can change each one. Your mod only saves the values you changed.

## Scripts

The game's scripts are written in Python, in a very old version: **2.1**. There are many things you know from newer
versions that don't exist yet, for example `with`, or `x if a else b`.

![A script of the game](images/script.png)

The scripts of each part of the city are in `python/`, for example `python/santamonica/santamonica.py`. Conversations and
connections can call the functions in them: choose **Something else, as code**.

> If you change one of these files, your mod contains the **whole** file. Then only one mod can change it: the last one
> in the list wins. It is better to put your own code into a file of its own, in your mod's folder under
> `blse/scripts/`. The [BLSE documentation](https://blse-docs.pages.dev) explains how.

**Show as code** in a conversation shows you what the choices from the lists look like in Python. That is a nice way to
learn it.

## Find mistakes before the game does

**Tools > Check scripts** (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>K</kbd>) reads all code in your mod, also the code in
conversations, connections and quests. It tells you what is wrong and where.

After you have played, **Tools > Log of the last game** shows what the game had to say. Click **Possible problems** to see
only the errors.
