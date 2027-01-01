import make from "./lean.mjs";

const open = async (file) => (await fetch(file)).body.pipeThrough(new DecompressionStream("gzip"));
const bytes = async (file) => new Uint8Array(await new Response(await open(file)).arrayBuffer());

async function load() {
  const [wasmBinary, library, pack] = await Promise.all(["lean.wasm.gz", "library.bin.gz", "modules.bin.gz"].map(bytes));
  const errors = [];
  const M = await make({ wasmBinary, printErr: (s) => errors.push(s) });
  M.FS.writeFile("/library.bin", library, { canOwn: true });
  const view = new DataView(pack.buffer), text = new TextDecoder();
  let at = view.getUint32(4, true);
  for (let n = view.getUint32(0, true), head = 8; n > 0; n--) {
    const length = view.getUint16(head, true), size = view.getUint32(head + 2, true);
    const name = "/m/" + text.decode(pack.subarray(head + 6, head + 6 + length));
    head += 6 + length;
    M.FS.mkdirTree(name.slice(0, name.lastIndexOf("/")));
    M.FS.writeFile(name, pack.subarray(at, at + size), { canOwn: true });
    at += size;
  }
  const str = (s) => BigInt(M.stringToNewUTF8(s));
  if (M._start(str("/library.bin"), str("/m"))) throw new Error(errors.join("\n"));
  return (request) => {
    const a = str(JSON.stringify(request)), p = M._answer(a);
    M._free(a);
    if (!p) throw new Error(errors.join("\n"));
    const reply = JSON.parse(M.UTF8ToString(Number(p)));
    M._free(p);
    return reply;
  };
}

const ready = load();
onmessage = async ({ data }) => {
  try { postMessage((await ready)(data)); } catch (e) { postMessage({ fail: String(e) }); }
};
