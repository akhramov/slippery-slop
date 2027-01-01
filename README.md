# Slop

This repo, and only this repo, contains slop for my personal use.

It is a collection of unrelated things, each in its own folder, written by an AI for one person.
No support, no promises, no roadmap.

## The slop

- [`ytunes`](ytunes): syncs music and podcasts to an iPod classic, in Lean 4
- [`firefox9`](firefox9): Firefox for 9front (Plan 9), in a window in rio

Each has a README of its own. Everything is built with Bazel from here:

```
bazel run -c opt //ytunes
bazel test //...
```

## Shared

- [`tools/lean`](tools/lean): static linking for Lean programs
- [`tools/format`](tools/format): formatting of the build files
