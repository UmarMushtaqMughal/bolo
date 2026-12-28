import { call, on } from "./bridge.js";
import { createBar } from "./bar.js";
import { createMini } from "./mini.js";
import { loudness } from "./voice.js";

const island = document.getElementById("island");

const LOOKS = {
  starting: "listening",
  recording: "listening",
  transcribing: "working",
  rewriting: "working",
  done: "done",
  failed: "problem",
};

/** The two designs. One that is not chosen is never made. In the settings file the
    bar goes by the name of the orb, which it replaced; see config.rs. */
const make = {
  orb: () => createBar(document.getElementById("bar")),
  mini: () => createMini(document.getElementById("mini")),
};
const made = {};

let look = null;
let resting;
let demonstration = [];
let activeMode = "";

function applySettings(config) {
  const { overlay, overlay_design: design } = config.interface;
  island.dataset.edge = overlay;
  island.dataset.design = design;
  document.getElementById("bar").dataset.edge = overlay;
  activeMode = config.modes.find((mode) => mode.id === config.active_mode)?.name ?? "";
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
  // Keep drawing until it is out of sight.
  clearTimeout(resting);
  resting = setTimeout(() => {
    look.stop();
    look.setState("idle");
    look.say("");
    look.hear?.("");
  }, 280);
}

function onStage({ stage, mode, message }) {
  endDemonstration();
  const next = LOOKS[stage];
  if (next) {
    look.setState(next);
    look.setMode?.(mode);
    appear();
  }
  if (message) {
    appear();
    if (stage !== "failed") {
      look.setState("idle");
    }
    look.say(message);
  } else if (next) {
    look.say("");
  }
}

/** The chosen design at work, for the settings. Nobody is listening. */
function demonstrate() {
  endDemonstration();
  const begun = performance.now();
  look.say("");
  look.setState("idle");
  look.setState("listening");
  look.setMode?.(activeMode);
  appear();
  demonstration = [
    setInterval(() => {
      const seconds = (performance.now() - begun) / 1000;
      look.setLevel(loudness(seconds), { seconds });
    }, 33),
    setTimeout(() => {
      clearInterval(demonstration[0]);
      look.setLevel(0);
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
      look.setLevel(update.level, update);
      break;
    case "preview":
      look.hear?.(update.text);
      break;
  }
});
on("note", (text) => {
  endDemonstration();
  look.setState("idle");
  look.say(text);
  appear();
});
on("demonstrate", demonstrate);
on("leave", leave);
on("config", applySettings);

applySettings((await call("snapshot")).config);
await call("overlay_loaded");
