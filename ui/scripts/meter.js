// How loud the microphone is, before and after the boost, on a scale an engineer
// would use. This test only measures Bolo’s own gain.

import { call } from "./bridge.js";
import { button, h, toast } from "./dom.js";
import { state, watch } from "./store.js";

/** The quiet end of the scale, in decibels. The loud end is 0. */
const QUIETEST = -70;
const TICKS = [-60, -40, -20, 0];
/** Less of a boost is not worth mentioning. */
const NOTICEABLE_DB = 3;

const share = (decibels) => Math.min(1, Math.max(0, 1 - decibels / QUIETEST));
const decibels = (value) => `${value <= QUIETEST ? "−∞" : `−${Math.abs(Math.round(value))}`} dB`;

export function createMeter() {
  let active = null;
  const stops = [];
  const help = "Speak for up to 15 seconds. The band marks a good voice level. Nothing is saved.";

  const line = (label) => {
    const level = h("div", { class: "meter-level" });
    const value = h("output", {}, "");
    return {
      cells: [h("span", {}, label), h("div", { class: "meter-track" }, h("div", { class: "meter-good" }), level), value],
      show(next) {
        level.style.setProperty("--level", next === null ? 0 : share(next));
        value.textContent = next === null ? "" : decibels(next);
      },
    };
  };
  const before = line("Your microphone");
  const after = line("In Bolo");
  const text = h("p", { class: "quiet" }, help);
  const start = button("Test", () => (active ? stop() : begin()));
  const element = h(
    "section",
    { class: "meter" },
    h(
      "div",
      { class: "meter-lines" },
      before.cells,
      after.cells,
      h("span", {}),
      h("div", { class: "meter-scale" }, TICKS.map((tick) => h("span", { vars: { "--level": share(tick) } }, tick === 0 ? "0 dB" : `−${-tick}`))),
    ),
    h("div", { class: "meter-foot" }, text, start),
  );

  function onLevels({ before_db: raw, after_db: boosted, boost_db: boost, heard }) {
    before.show(raw);
    after.show(boosted);
    if (!heard) {
      text.textContent = "Say something.";
    } else if (!state.config.audio.boost) {
      text.textContent = boost >= NOTICEABLE_DB ? `This is quiet. The boost would add ${Math.round(boost)} dB, but it is off.` : "Loud enough.";
    } else if (boost >= NOTICEABLE_DB) {
      text.textContent = `Quiet voice. Bolo is adding ${Math.round(boost)} dB without changing Windows volume.`;
    } else {
      text.textContent = "Loud enough. No boost is needed.";
    }
  }

  function checkVisibility() {
    if (document.hidden) {
      stop();
    }
  }

  async function begin() {
    const id = Date.now();
    active = id;
    start.textContent = "Stop";
    text.textContent = "Listening for speech…";
    document.addEventListener("visibilitychange", checkVisibility);
    stops.push(
      watch("microphone-test", onLevels),
      watch("microphone-test-ended", (ended) => {
        if (ended === active) {
          stop(false);
        }
      }),
    );
    const timer = setTimeout(stop, 15000);
    stops.push(() => clearTimeout(timer));
    try {
      await call("start_microphone_test", { id });
      if (id !== active) {
        await call("stop_microphone_test", { id });
      }
    } catch (problem) {
      if (id === active) {
        stop(false);
        toast(String(problem), "problem");
      }
    }
  }

  function stop(notify = true) {
    const id = active;
    if (!id) {
      return;
    }
    active = null;
    document.removeEventListener("visibilitychange", checkVisibility);
    stops.splice(0).forEach((off) => off());
    if (notify) {
      call("stop_microphone_test", { id }).catch((problem) => toast(String(problem), "problem"));
    }
    start.textContent = "Test";
    before.show(null);
    after.show(null);
    text.textContent = help;
  }

  return { element, stop };
}
