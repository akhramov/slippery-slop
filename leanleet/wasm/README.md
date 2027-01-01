# Lean inside the add-on

An experiment: Lean itself as WebAssembly, so that the extension needs no helper program. It works, but
Bazel does not build it yet, and the helper is still what `//leanleet:install` installs.

Measured with Lean 4.37.1, emscripten 6.0.0 and Firefox 162, on a fast desktop:

| | |
|---|---|
| The add-on | 83 MB (Lean 19, its library 59, the C library 5), all gzip |
| From nothing to the first C | 2.4 s |
| After a change | about 0.1 to 0.5 s |
| C for the 26 solutions | the same as from the same code run natively |

Against the helper, 10 of the 26 differ a little, because only the public halves of Lean's library are in
it (the private ones are twice as much again). All of them pass their tests.

## Limits

- Firefox gives workers little stack. An `else if` chain of 20 or 20 `if` lines in one `do` are fine, 40
  and 50 are not. On the main thread of a page, 60 and 50 are. Then the worker has to start again.
- It needs 64-bit memory, as Lean's `.olean` files are for 64 bits.
- There is only `Init` and `Std.Data` to import.
- GMP is LGPL, and would be part of what we give out.

## How it was built

1. Lean's own C: `lean -c` for everything that `Init`, `Std` and `Lean` import, 2484 modules.
2. Lean's C++ (`src/{runtime,kernel,library,util,initialize}`) with `lean4.patch`, without
   `LEAN_MULTI_THREAD`, so that whoever waits for a task runs it. `uv.c` is the little that it needs of libuv.
   Traps stand in for the five `lean_uv_{tcp,udp}_*` functions that are then missing.
3. `symtab.py` makes the table that replaces `dlsym`: the interpreter looks up compiled functions by name.
4. GMP 6.3.0 with `--host=wasm64-unknown-none --disable-assembly`.
5. Everything and `browser.c` with `emcc -O2 -sMEMORY64=1 -fwasm-exceptions -sALLOW_MEMORY_GROWTH=1
   -sMAXIMUM_MEMORY=8589934592 -sSTACK_SIZE=67108864 -Wl,--gc-sections --no-entry -sFORCE_FILESYSTEM=1
   -sEXPORTED_RUNTIME_METHODS=FS,stringToNewUTF8,UTF8ToString -sEXPORTED_FUNCTIONS=_malloc,_free,_start,_answer`.
   The link takes a minute and 6.5 GB.
6. `pack.py` puts the `.olean`, `.ir` and `.ir.sig` of `Init` and `Std.Data` in one file.
7. `extension/` and `../extension/{bridge,page}.js` with the three files, each gzip, are the add-on.
