// Runs Lean in a worker, which starts again when it crashed or takes too long.
let worker = null;
let lastId = 0;
const waiting = new Map();

function stop(error) {
  worker?.terminate();
  worker = null;
  for (const { done, timer } of waiting.values()) { clearTimeout(timer); done({ error }); }
  waiting.clear();
}

function start() {
  worker = new Worker("worker.js", { type: "module" });
  worker.onmessage = ({ data }) => {
    if (data.fail) {
      return stop(data.fail.includes("too much recursion")
        ? "This is nested too deeply for Lean in Firefox. Split it into smaller functions." : data.fail);
    }
    const w = waiting.get(data.id);
    if (!w) return;
    clearTimeout(w.timer);
    waiting.delete(data.id);
    w.done(data);
  };
  worker.onerror = (e) => stop(e.message);
}

browser.runtime.onMessage.addListener(({ signature, source }) => {
  if (!worker) start();
  const id = ++lastId;
  return new Promise((done) => {
    waiting.set(id, { done, timer: setTimeout(() => stop("Lean took more than 60 seconds."), 60000) });
    worker.postMessage({ id, signature, source });
  });
});
