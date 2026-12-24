# How the ear of `bck-voice` was taught

`crates/bck-voice/data/net.bin` (the recogniser), `words.gz` and `rules.gz` (how words sound) come from
these scripts. Nothing here is needed to build the editor.

`D` is a folder with a `data` folder in it, and with these scripts beside that:

- `data/libri/`: LibriSpeech `dev-clean` and `test-clean` (openslr.org/12), unpacked
- `data/align/dev-clean`, `data/align/test-clean`: its alignments (zenodo.org/records/2619474)
- `data/dict/cmudict.dict`: the CMU dictionary (github.com/cmusphinx/cmudict)
- `data/libri.list`: the full path of every `.flac`, one a line

| Step | Command |
|---|---|
| what the recogniser sees | `cargo run --release -p bck-voice --example bands D/data/libri.list D/data/libri_b` |
| which sound is where | `python labels.py D/data` |
| teach (numpy, torch with CUDA) | `python train.py D D/a.pt <steps> 128` |
| write the net | `python export.py D D/a.pt crates/bck-voice/data/net.bin` |
| words and rules | `python dict.py D/data crates/bck-voice/data` |

One speaker in ten is held back. `evalset.py` writes lists of what those say (and, if there is a
`game.pairs`, of the game's voices with their own `.lip` files), `--example listen` hears them, and
`eval.py` compares. Last result, for people it had never heard: ends of words 10 ms off in the
middle, 96% within 50 ms.

The game's own voices were not used for teaching, only for checking.
