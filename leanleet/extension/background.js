// Passes requests to the `leanleet` program, which is running as long as there are any.

let port = null;
let lastId = 0;
const waiting = new Map();

function connect() {
  port = browser.runtime.connectNative("leanleet");
  port.onMessage.addListener((reply) => {
    waiting.get(reply.id)?.(reply);
    waiting.delete(reply.id);
  });
  port.onDisconnect.addListener((p) => {
    port = null;
    const why = p.error ? p.error.message : "it stopped";
    const error = `leanleet does not run (${why}). Install it with: bazel run //leanleet:install`;
    for (const done of waiting.values()) done({ error });
    waiting.clear();
  });
}

browser.runtime.onMessage.addListener(({ signature, source }) => {
  if (!port) connect();
  const id = ++lastId;
  return new Promise((done) => {
    waiting.set(id, done);
    port.postMessage({ id, signature, source });
  });
});
