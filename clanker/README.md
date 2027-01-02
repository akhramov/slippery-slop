# Clanker

A font that looks like the lettering that image models paint when they want words to look cool: heavy capitals from a
brush that runs dry.

![The word Clanker in cream brush letters on orange sun rays](screenshots/title.png)

- Every character is drawn three times, and the font takes turns (`calt`), so that doubled letters differ.
- **Hallucinate** (`ss01`) has a fourth drawing of each, with one stroke too many.
- Small letters are shorter capitals.
- English, the digits, punctuation and the more common accented letters. No Cyrillic or Greek.

![The word Zoooom twice: with letters that take turns, and hallucinated](screenshots/letters.png)

![Made-up signs, such as Fresh coffee, Monster truck yoga and Adopt a goose](screenshots/signs.png)

## Building

    bazel test //clanker/...
    bazel build //clanker           # bazel-bin/clanker/clanker.zip
    bazel build //clanker:font      # only bazel-bin/clanker/Clanker.ttf

The zip has the font, its license, and `index.html`, a page to try it on.

## How it works

It is all drawn by a program in Rust, without other fonts or libraries. `src/letters.rs` has the few strokes that each
letter is made of. `src/brush.rs` paints them on a grid with ragged ends, streaks and a shaky hand, `src/trace.rs`
finds the outlines, and `src/font.rs` writes the TrueType file with its kerning. The result is the same every time.

## License

This folder, with the font and the program that draws it, is under the [SIL Open Font License 1.1](OFL.txt): free to
use, change and share, also commercially, but not to sell by itself. What is written with the font is not affected.
