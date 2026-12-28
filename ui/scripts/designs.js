// The choice of designs of what shows that Bolo listens, each with
// a picture of itself. The pictures move only while the pointer is on them.

import { createOrb } from "./orb.js";
import { createBar } from "./bar.js";
import { h } from "./dom.js";
import { createMini } from "./mini.js";
import { loudness } from "./voice.js";

/** The first name is the one in the settings file; see config.rs. */
const DESIGNS = [
  ["bar", "Bar", "Your voice, the mode, the time, and your words while you say them."],
  ["orb", "Orb", "The original glowing ball, with your words underneath."],
  ["mini", "Mini", "A small oval of dark glass, and the lightest choice. Green while you speak, blue while Bolo writes, red when something went wrong."],
];

function picture(design) {
  if (design === "orb") {
    const canvas = h("canvas", { class: "orb" });
    return { element: canvas, make: () => createOrb(canvas) };
  }
  if (design === "bar") {
    const bar = h("span", { class: "bar" });
    return { element: bar, make: () => createBar(bar) };
  }
  const mini = h("span", { class: "mini" }, h("span", { class: "bars" }), h("span", { class: "words" }));
  return { element: mini, make: () => createMini(mini) };
}

function card([design, name, text], chosen, onChoose) {
  const { element, make } = picture(design);
  let look = null;
  let voice;
  let settle;

  const move = () => {
    clearTimeout(settle);
    clearInterval(voice);
    look ??= make();
    look.setState("listening");
    look.start();
    const begun = performance.now();
    voice = setInterval(() => {
      const seconds = (performance.now() - begun) / 1000;
      look.setLevel(loudness(seconds + 0.2), { seconds });
    }, 33);
  };
  const rest = () => {
    clearInterval(voice);
    look?.setState("idle");
    look?.stop();
  };

  const input = h("input", {
    type: "radio",
    name: "overlay-design",
    value: design,
    checked: design === chosen,
    onChange: () => onChoose(design),
  });
  const label = h(
    "label",
    { class: "design", onPointerenter: move, onPointerleave: rest },
    h("span", { class: "design-screen", "aria-hidden": "true" }, element),
    h("span", { class: "design-name" }, input, name),
    h("span", { class: "design-text" }, text),
  );
  // Drawn once it has a size.
  const seen = new IntersectionObserver(([entry]) => {
    if (entry.isIntersecting) {
      seen.disconnect();
      // Draw one short sample. Otherwise a stopped WebGL canvas is blank.
      move();
      look.setMode?.("Clean");
      settle = setTimeout(rest, 420);
    }
  });
  seen.observe(label);
  return label;
}

/** `onChoose` gets the name of the design. */
export function designChoice(chosen, onChoose) {
  return h(
    "div",
    { class: "designs", role: "radiogroup", "aria-label": "What you see while you speak" },
    DESIGNS.map((design) => card(design, chosen, onChoose)),
  );
}
