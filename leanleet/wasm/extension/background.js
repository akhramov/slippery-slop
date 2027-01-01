// Runs Lean in a worker, as that can be stopped. Firefox gives workers little stack, so what is nested too
// deeply there is tried again on this thread, which has about twice as much. This one cannot be stopped.
// So nothing gets here because it took too long.

import { load, TooDeep } from "./load.js";

// Firefox stops the whole add-on after 30 seconds in which it gets no events, and then nobody gets an answer.
const MAX_SECONDS = 25;

let worker = null;
let here = null;
let lastId = 0;
const waiting = new Map();

function finish(id, reply) {
  const w = waiting.get(id);
  if (!w) return;
  clearTimeout(w.timer);
  waiting.delete(id);
  w.done(reply);
}

function fail(error) {
  worker?.terminate();
  worker = null;
  for (const id of [...waiting.keys()]) finish(id, { error });
}

function send(w) {
  clearTimeout(w.timer);
  w.timer = setTimeout(() => fail(`Lean took more than ${MAX_SECONDS} seconds.`), MAX_SECONDS * 1000);
  worker.postMessage(w.request);
}

function start() {
  worker = new Worker("worker.js", { type: "module" });
  worker.onerror = (e) => fail(e.message);
  worker.onmessage = ({ data }) => {
    if (!data.broken) return finish(data.id, data);
    if (!data.deep) return fail(data.broken);
    const { request } = waiting.get(data.id) ?? {};
    clearTimeout(waiting.get(data.id)?.timer);
    // This Lean is of no use any more. The next one is then ready for the next change.
    worker.terminate();
    start();
    for (const [id, w] of waiting) if (id !== data.id) send(w);
    if (request) again(request);
  };
}

async function again(request) {
  try {
    here ??= load();
    finish(request.id, (await here)(request));
  } catch (e) {
    here = null;
    finish(request.id, e instanceof TooDeep ? tooDeep(request.source, e.line) : { error: String(e) });
  }
}

function tooDeep(source, line) {
  const lines = source.split("\n");
  line = Math.min(line, lines.length);
  // Comments and attributes can come before the name.
  let name = null;
  for (let i = line - 1; i < lines.length && !name; i++) {
    name = lines[i].match(/^\s*(?:@\[.*?\]\s*)?(?:\w+\s+)*?(?:def|theorem|abbrev|instance|lemma)\s+([^\s:({[]+)/);
    if (name) line = i + 1;
  }
  const what = name ? `\`${name[1]}\`` : "This";
  return {
    c: null,
    messages: [{
      severity: "error", line, column: 0, endLine: line, endColumn: lines[line - 1].length,
      text: `${what} is too deeply nested for Lean in Firefox. ` +
        "Split it into smaller functions, or use `match` instead of a long `else if`.",
    }],
  };
}

browser.runtime.onMessage.addListener(({ signature, source }) => {
  if (!worker) start();
  const request = { id: ++lastId, signature, source };
  return new Promise((done) => {
    const w = { request, done, timer: 0 };
    waiting.set(request.id, w);
    send(w);
  });
});
