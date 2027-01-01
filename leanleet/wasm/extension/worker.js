import { load, TooDeep } from "./load.js";

const ready = load();
onmessage = async ({ data }) => {
  try {
    postMessage((await ready)(data));
  } catch (e) {
    postMessage({ id: data.id, broken: String(e), deep: e instanceof TooDeep });
  }
};
