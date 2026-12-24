# Training the `bck-voice` lip-sync model

These scripts generate `crates/bck-voice/data/net.bin` (the phoneme recognition model) along with `words.gz` and
`rules.gz` (pronunciation data). You do not need anything in this directory to build the editor.

## Dataset layout

Place a `data` directory inside a working folder `D` alongside these scripts:

- `data/libri/`: unpacked LibriSpeech `dev-clean` and `test-clean` (openslr.org/12)
- `data/align/dev-clean`, `data/align/test-clean`: corresponding forced alignments (zenodo.org/records/2619474)
- `data/dict/cmudict.dict`: CMU Pronouncing Dictionary (github.com/cmusphinx/cmudict)
- `data/libri.list`: full paths to every `.flac` file, one per line

## Pipeline

| Step | Command |
|---|---|
| Extract acoustic features | `cargo run --release -p bck-voice --example bands D/data/libri.list D/data/libri_b` |
| Build frame labels | `python labels.py D/data` |
| Train model (NumPy + CUDA PyTorch) | `python train.py D D/a.pt <steps> 128` |
| Export weights | `python export.py D D/a.pt crates/bck-voice/data/net.bin` |
| Build pronunciation tables | `python dict.py D/data crates/bck-voice/data` |

## Evaluation

One in ten speakers is held out for validation. `evalset.py` generates test lists for those speakers (plus any
`game.pairs` file pairing game audio with vanilla `.lip` files), `--example listen` runs inference, and `eval.py`
scores the output. On unseen speakers, the latest model achieves a median word-end error of 10 ms, with 96% of word
ends within 50 ms.

The game's own voice files are used strictly for evaluation, never for training.
