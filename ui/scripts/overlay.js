import { call, on } from "./bridge.js";
import { createMini } from "./mini.js";
import { createOrb } from "./orb.js";
import { loudness } from "./voice.js";

const island = document.getElementById("island");
const caption = document.getElementById("caption");

const LOOKS = {
  starting: "listening",
  recording: "listening",
  transcribing: "working",
  rewriting: "working",
  done: "done",
  failed: "problem",
};

/** The two designs. One that is not chosen is never made. */
const make = {
  orb: () => createOrb(document.getElementById("orb")),
  mini: () => createMini(document.getElementById("mini")),
};
const made = {};

let design = "orb";
let look = null;
let modes = [];
let resting;
let demonstration = [];

function applySettings(config) {
  modes = config.modes;
  island.dataset.edge = config.interface.overlay;
  design = config.interface.overlay_design;
  island.dataset.design = design;
  const next = (made[design] ??= make[design]());
  if (look !== next) {
    look?.stop();
    look = next;
  }
}

function appear() {
  clearTimeout(resting);
  look.start();
  island.classList.add("here");
}

function leave() {
  endDemonstration();
  island.classList.remove("here");
  caption.classList.remove("shown");
  // Keep drawing until it is out of sight.
  clearTimeout(resting);
  resting = setTimeout(() => {
    look.stop();
    look.setState("idle");
    say("");
    caption.replaceChildren();
  }, 280);
}

/** A few words. The mini has room only for messages, not for the words so far.
    `tail` keeps the newest words of a long sentence in view. */
function say(text, { tail = false, message = false } = {}) {
  if (design === "mini") {
    look.say(message ? text : "");
    return;
  }
  if (!text) {
    caption.classList.remove("shown");
    return;
  }
  const line = document.createElement("span");
  line.textContent = text;
  caption.classList.toggle("message", message);
  caption.classList.remove("tail");
  caption.replaceChildren(line);
  caption.classList.toggle("tail", tail && line.offsetWidth > caption.clientWidth);
  caption.classList.add("shown");
}

function onStage({ stage, mode, message }) {
  endDemonstration();
  const next = LOOKS[stage];
  if (next) {
    appear();
    look.setState(next);
  }
  if (stage === "starting") {
    // Say so when the result will differ from what is spoken.
    const rewrites = modes.some((candidate) => candidate.name === mode && candidate.kind === "rewrite");
    say(rewrites ? mode : "");
  } else if (message) {
    appear();
    if (design === "mini" && stage !== "failed") {
      look.setState("idle");
    }
    say(message, { message: true });
  } else if (design === "mini") {
    say("");
  }
}

function setLevel(level) {
  look.setLevel(level);
  island.style.setProperty("--level", level.toFixed(3));
}

/** The chosen design at work, for the settings. Nobody is listening. */
function demonstrate() {
  endDemonstration();
  const begun = performance.now();
  appear();
  look.setState("listening");
  say("");
  demonstration = [
    setInterval(() => setLevel(loudness((performance.now() - begun) / 1000)), 33),
    setTimeout(() => {
      clearInterval(demonstration[0]);
      setLevel(0);
      look.setState("working");
    }, 2500),
  ];
}

function endDemonstration() {
  const [voice, work] = demonstration;
  clearInterval(voice);
  clearTimeout(work);
  demonstration = [];
}

on("dictation", (update) => {
  switch (update.type) {
    case "stage":
      onStage(update);
      break;
    case "level":
      setLevel(update.level);
      break;
    case "preview":
      say(update.text, { tail: true });
      break;
  }
});
on("note", (text) => {
  endDemonstration();
  appear();
  look.setState("idle");
  say(text, { message: true });
});
on("demonstrate", demonstrate);
on("leave", leave);
on("config", applySettings);

applySettings((await call("snapshot")).config);
await call("overlay_loaded");
