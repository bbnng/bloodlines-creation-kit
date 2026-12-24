# Voices

[← User Guide](README.md)

New dialogue lines start silent: the subtitles appear, but the NPC doesn't speak. You can attach custom voice recordings
to any line.

## Attaching a voice line

1. Record your audio using any microphone or recorder. Supported formats are WAV, MP3, OGG, FLAC, and M4A.
2. Open the conversation and select the NPC line.
3. Click **Add voice…** in the right-hand panel and pick your audio file.

The editor generates **lip sync** automatically so the character's mouth matches the spoken audio.

If a line has alternate text for a female player character, attach a second recording for that variant; otherwise female
players will hear silence on that line.

## Reviewing and adjusting lip sync

Open **Tools > Voices and lip sync** (<kbd>Ctrl</kbd>+<kbd>L</kbd>) to browse all voice lines, play them back, and
inspect the generated mouth animation.

![A line of Mercurio's](images/voices.png)

- Click **▷** to play the full clip, or click any word to play from that point. The red bars indicate mouth openness.
- If the lip sync looks off, check the **What is said** transcript to make sure it matches the spoken words, then click
  **Make lip sync again**.
- For non-English recordings, leave **What is said** blank so the alignment runs purely on audio acoustics.
- Filter by **Without lip sync** to find recordings that still need lip-sync data.

You can also override vanilla voice files using **Replace recording…**.

## Recording tips

- Record in a quiet room and stay reasonably close to the microphone.
- Deliver each line naturally as a separate take; recording one file per line is much easier than slicing a long track.
- All audio processing runs locally on your PC. Recordings are never uploaded anywhere.
- Always get permission before using someone else's voice, including AI-generated voices.
