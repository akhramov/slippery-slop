// Loads Lean, in a worker or on the add-on's own thread.

import make from "./lean.js";

/// The files in a .tar.gz, by name.
async function unpack(url) {
  const plain = (await fetch(url)).body.pipeThrough(new DecompressionStream("gzip"));
  const tar = new Uint8Array(await new Response(plain).arrayBuffer());
  const text = (from, length) => new TextDecoder().decode(tar.subarray(from, from + length)).split("\0")[0];
  const files = new Map();
  let long = null;
  for (let at = 0; tar[at]; ) {
    const size = parseInt(text(at + 124, 12), 8);
    const type = text(at + 156, 1);
    const from = at + 512;
    // A name over 100 characters comes as a file of its own.
    if (type === "L") long = text(from, size);
    else {
      if (type === "0") files.set((long ?? text(at, 100)).replace(/^\.\//, ""), tar.subarray(from, from + size));
      long = null;
    }
    at = from + Math.ceil(size / 512) * 512;
  }
  return files;
}

/// Lean has no more stack. What it was doing is lost, and so is this Lean: it has to be loaded again.
export class TooDeep extends Error {
  constructor(line) {
    super("too deep");
    this.line = line;
  }
}

/// Gives a function that answers requests.
export async function load() {
  const [main, modules] = await Promise.all(["lean.tar.gz", "modules.tar.gz"].map(unpack));
  const errors = [];
  const lean = await make({ wasmBinary: main.get("lean.wasm"), printErr: (s) => errors.push(s) });
  const { FS } = lean;
  FS.writeFile("/library.bin", main.get("library.bin"), { canOwn: true });
  for (const [name, content] of modules) {
    FS.mkdirTree("/" + name.slice(0, name.lastIndexOf("/")));
    FS.writeFile("/" + name, content, { canOwn: true });
  }
  // Pointers have 64 bits.
  const string = (s) => BigInt(lean.stringToNewUTF8(s));
  if (lean._start(string("/library.bin"), string("/modules"), string("/line"))) throw new Error(errors.join("\n"));

  return (request) => {
    errors.length = 0;
    FS.writeFile("/line", "1");
    const question = string(JSON.stringify(request));
    let answer;
    try {
      answer = lean._answer(question);
    } catch (e) {
      if (e instanceof InternalError && e.message.includes("recursion")) {
        throw new TooDeep(Number(FS.readFile("/line", { encoding: "utf8" })));
      }
      throw e;
    }
    lean._free(question);
    if (!answer) throw new Error(errors.join("\n"));
    const reply = JSON.parse(lean.UTF8ToString(Number(answer)));
    lean._free(answer);
    return reply;
  };
}
