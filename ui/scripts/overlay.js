import { call, on } from "./bridge.js";
import { createOrb } from "./orb.js";

const island = document.getElementById("island");
const caption = document.getElementById("caption");
const orb = createOrb(document.getElementById("orb"));

const LOOKS = {
  starting: "listening",
  recording: "listening",
  transcribing: "working",
  rewriting: "working",
  done: "done",
  failed: "problem",
};

let modes = [];
let resting;

function applySettings(config) {
  modes = config.modes;
  island.dataset.edge = config.interface.overlay;
}

function appear() {
  clearTimeout(resting);
  orb.start();
  island.classList.add("here");
}

function leave() {
  island.classList.remove("here");
  caption.classList.remove("shown");
  // Keep drawing until it is out of sight.
  clearTimeout(resting);
  resting = setTimeout(() => {
    orb.stop();
    orb.setState("idle");
    caption.replaceChildren();
  }, 280);
}

/** Text below the orb. `tail` keeps the newest words of a long sentence in view. */
function say(text, { tail = false, message = false } = {}) {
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
  const look = LOOKS[stage];
  if (look) {
    appear();
    orb.setState(look);
  }
  if (stage === "starting") {
    // Say so when the result will differ from what is spoken.
    const rewrites = modes.some((candidate) => candidate.name === mode && candidate.kind === "rewrite");
    say(rewrites ? mode : "");
  } else if (message) {
    appear();
    say(message, { message: true });
  }
}

on("dictation", (update) => {
  switch (update.type) {
    case "stage":
      onStage(update);
      break;
    case "level":
      orb.setLevel(update.level);
      island.style.setProperty("--level", update.level.toFixed(3));
      break;
    case "preview":
      say(update.text, { tail: true });
      break;
  }
});
on("note", (text) => {
  appear();
  orb.setState("idle");
  say(text, { message: true });
});
on("leave", leave);
on("config", applySettings);

applySettings((await call("snapshot")).config);
