// Between page.js, which has to run as part of the page to use its editor, and background.js. The page
// itself can send requests too. So leanleet keeps Lean from all files and from the network.

window.addEventListener("message", async (event) => {
  if (event.source !== window || event.data?.leanleet !== "request") return;
  const { id, signature, source } = event.data;
  let reply;
  try {
    reply = await browser.runtime.sendMessage({ signature, source });
  } catch (e) {
    reply = { error: String(e.message ?? e) };
  }
  window.postMessage({ ...reply, leanleet: "reply", id }, window.origin);
});
