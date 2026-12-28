// The choice between the two designs of what shows that Bolo listens, each with
// a picture of itself. The pictures move only while the pointer is on them.

import { h } from "./dom.js";
import { createMini } from "./mini.js";
import { createOrb } from "./orb.js";
import { loudness } from "./voice.js";

const DESIGNS = [
  ["mini", "Mini", "A small oval of dark glass, and the lightest choice. Its bars are green while you speak, blue while Bolo writes, and red when something went wrong."],
  ["orb", "Orb", "A glowing ball, and below it your words while you say them."],
];

function picture(design) {
  if (design === "orb") {
    const canvas = h("canvas", { class: "orb" });
    return { element: canvas, make: () => createOrb(canvas) };
  }
  const oval = h("span", { class: "mini" }, h("span", { class: "bars" }), h("span", { class: "words" }));
  return { element: oval, make: () => createMini(oval) };
}

function card([design, name, text], chosen, onChoose) {
  const { element, make } = picture(design);
  let look = null;
  let voice;
  let still;

  const move = () => {
    clearInterval(voice);
    clearTimeout(still);
    look ??= make();
    look.setState("listening");
    look.start();
    const begun = performance.now();
    voice = setInterval(() => look.setLevel(loudness((performance.now() - begun) / 1000 + 0.2)), 33);
  };
  /** Stops in the middle of a word, so that there is something to see. */
  const rest = (after = 0) => {
    clearTimeout(still);
    still = setTimeout(() => {
      clearInterval(voice);
      look?.stop();
    }, after);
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
    { class: "design", onPointerenter: move, onPointerleave: () => rest() },
    h("span", { class: "design-screen", "aria-hidden": "true" }, element),
    h("span", { class: "design-name" }, input, name),
    h("span", { class: "design-text" }, text),
  );
  // Drawn once it has a size.
  const seen = new IntersectionObserver(([entry]) => {
    if (entry.isIntersecting) {
      seen.disconnect();
      move();
      rest(420);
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
