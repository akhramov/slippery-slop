# Slop

This repo, and only this repo, contains slop for my personal use.

It is a collection of unrelated things, each in its own folder, written by an AI for one person.
No support, no promises, no roadmap.

## The slop

- [`ytunes`](ytunes): syncs music and podcasts to an iPod classic, in Lean 4
- [`burrow`](burrow): a web browser for 9front (Plan 9), based on Mozilla's open source code
- [`emacs9`](emacs9): GNU Emacs for 9front, an unofficial port. This folder, and no other, is under the GPL
- [`kobold`](kobold): converts MOBI books and PDFs on a Kobo reader, in Lean 4
- [`leanleet`](leanleet): adds Lean 4 to the languages on LeetCode, with an extension for Firefox
- [`clanker`](clanker): a monospaced font of brush strokes, for code that has to look cool, under the Open Font License

Each has a README of its own. Everything is built with Bazel from here:

```
bazel run -c opt //ytunes
bazel test //...
```

## Shared

- [`tools/lean`](tools/lean): static linking for Lean programs, and building them for 32-bit ARM
- [`tools/format`](tools/format): formatting of the build files
