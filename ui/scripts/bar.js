// The bar: a strip at the edge of the screen with your voice in it, what will be
// made of your words, how long you have been speaking, and the words so far.

import { clock, h } from "./dom.js";
import { createWave } from "./wave.js";

/** Less of a boost is not worth mentioning. */
const NOTICEABLE_DB = 3;

export function createBar(element) {
  const canvas = h("canvas", { "aria-hidden": "true" });
  const mode = h("span", {});
  const boost = h("span", {});
  const time = h("time", {});
  const message = h("p", { class: "bar-message", dir: "auto" });
  const words = h("p", { class: "bar-words", dir: "auto" });
  element.replaceChildren(
    h("div", { class: "bar-line" }, h("span", { class: "bar-dot" }), canvas, h("span", { class: "bar-facts" }, mode, boost, time), message),
    words,
  );
  const wave = createWave(canvas);
  let state = "idle";

  return {
    /** The strip moves only between start and stop. */
    start() {
      if (state === "listening") {
        wave.listen();
      }
    },
    stop() {
      wave.rest();
    },
    /** listening, working, done, problem or idle */
    setState(next) {
      const isNew = next !== state;
      state = next;
      element.dataset.state = next;
      element.style.setProperty("--level", 0);
      if (next === "listening" && isNew) {
        time.textContent = clock(0);
        boost.textContent = "";
        words.replaceChildren();
        wave.rest();
        wave.listen();
      } else if (next === "working") {
        wave.work();
      }
    },
    setLevel(level, { seconds, boost: added = 0 } = {}) {
      wave.push(level);
      element.style.setProperty("--level", level.toFixed(3));
      if (seconds !== undefined) {
        time.textContent = clock(seconds * 1000);
      }
      boost.textContent = added >= NOTICEABLE_DB ? `+${Math.round(added)} dB` : "";
    },
    setMode(name) {
      mode.textContent = name;
    },
    /** What was understood so far. */
    hear(text) {
      words.replaceChildren(...(text ? [h("span", {}, text)] : []));
    },
    /** A message in place of everything else. */
    say(text) {
      message.textContent = text;
      element.classList.toggle("told", Boolean(text));
      if (text) {
        words.replaceChildren();
      }
    },
  };
}
