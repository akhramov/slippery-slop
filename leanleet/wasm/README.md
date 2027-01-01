# Lean inside the add-on

The Firefox add-on, with Lean itself in it as WebAssembly.

    bazel build //leanleet/wasm:extension

That makes `bazel-bin/leanleet/wasm/leanleet-wasm.xpi`. To try it, load that as a temporary add-on in
`about:debugging#/runtime/this-firefox`. The first build
compiles all of Lean, which takes more than half an hour of processor time, and 7 GB of memory to link.

## What is too deep

Lean goes one call deeper for each thing in another thing, and Firefox gives little stack. In a worker, 34
`else if`s are fine, and so are 34 `if` lines in one `do`, or 17 `if`s in each other. What is too deep there
is tried again on the add-on's own thread, which has about twice as much. If that is not enough either, the
error is at the definition, and says what to do: split it into smaller functions, or use `match` instead of
a long `else if`. Lean is gone when that happens, and is loaded again.

What takes over 25 seconds, such as an endless `#eval`, is stopped. That works only in the worker, so such a
thing is not tried again. Firefox stops the add-on, and so Lean, when it has had nothing to do for 30
seconds. The next change then takes the two seconds more that loading Lean takes.

## How it is made

- `//tools/lean:lean4-wasm.patch` is what Lean's own source needs: whoever waits for a task runs it, as there
  are no threads. Numbers in Lean's released `.olean` files, which are as GMP has them, are changed to Lean's
  own when they are loaded. There is no GMP.
- `Symbols.lean` makes the table that Lean's interpreter finds compiled functions with.
- `Leanleet/Inside.lean` calls Lean in the same program, as a browser cannot start another one. `bazel build
  //leanleet/solutions:...` does start Lean, with `Leanleet/Compile.lean`.
- There are only the public halves of `Init` and `Std.Data` to import, as the rest is twice as much again.
  For some solutions the C differs a little from Bazel's because of that.

## A new version

Raise `version` in `extension/manifest.json`, and push a tag with it, like `leanleet-1.1`.
[GitHub](../../.github/workflows/leanleet-release.yml) then builds the add-on, has Mozilla sign it and makes a
release of it. That needs the secrets `AMO_API_KEY` and `AMO_API_SECRET`, which are from
https://addons.mozilla.org/developers/addon/api/key/. `amo.json` is what Mozilla's reviewers are told.

Firefox looks for updates in `updates.json` on `master`, so add the version there once the release is out:

    { "version": "1.1", "update_link": "https://github.com/akhramov/slippery-slop/releases/download/leanleet-1.1/leanleet-1.1.xpi" }
