# Clanker

A monospaced font for code that has to look cool: leaning capitals from a fast, dry brush, with tails that split into
spikes.

![The word Clanker in cream brush letters on orange sun rays](screenshots/title.png)

- Every character is drawn three times, and the font takes turns (`calt`), so that doubled letters differ.
- **Hallucinate** (`ss01`) has a fourth drawing of each, with one stroke too many.
- Small letters look like capitals, but `i` and `j` have dots, and `I` has bars. Zero has a dot inside.
- All of ASCII, Norwegian, and the more common accented letters. No Cyrillic or Greek.

![Lean code in the font, in an editor's colours](screenshots/code.png)

![The word Zoooom twice: with letters that take turns, and hallucinated](screenshots/letters.png)

![Made-up signs, such as Fresh coffee, Monster truck yoga and Adopt a goose](screenshots/signs.png)

## Installing

Get `Clanker.ttf` from the [releases](https://github.com/akhramov/slippery-slop/releases). On Linux, put it in
`~/.local/share/fonts` and run `fc-cache`. Then choose **Clanker** in the editor.

## Building

    bazel test //clanker/...
    bazel build //clanker           # bazel-bin/clanker/clanker.zip
    bazel build //clanker:font      # only bazel-bin/clanker/Clanker.ttf

The zip has the font, its license, and `index.html`, a page to try it on.

A tag like `clanker-1.0`, with the version that is in `src/font.rs`, makes a release.

## How it works

It is all drawn by a program in Rust, without other fonts or libraries. `src/letters.rs` has the few strokes that each
letter is made of. `src/brush.rs` paints them on a grid with spikes, streaks and a shaky hand, `src/trace.rs` finds the
outlines and makes them lean, and `src/font.rs` writes the TrueType file. The result is the same every time.

## License

This folder, with the font and the program that draws it, is under the [SIL Open Font License 1.1](OFL.txt): free to
use, change and share, also commercially, but not to sell by itself. What is written with the font is not affected.
