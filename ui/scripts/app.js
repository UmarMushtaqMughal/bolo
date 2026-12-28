import { call, on } from "./bridge.js";
import { h, icon, toast } from "./dom.js";
import { dress, place } from "./glass.js";
import { createMark } from "./mark.js";
import { load, listen, state, watch } from "./store.js";
import * as dictate from "./pages/dictate.js";
import * as history from "./pages/history.js";
import * as files from "./pages/files.js";
import * as meetings from "./pages/meetings.js";
import * as modes from "./pages/modes.js";
import * as words from "./pages/words.js";
import * as models from "./pages/models.js";
import * as settings from "./pages/settings.js";

const PAGES = [
  ["dictate", "Dictate", "speak", dictate],
  ["history", "History", "history", history],
  ["files", "Files", "files", files],
  ["meetings", "Meetings", "meetings", meetings],
  ["modes", "Modes", "modes", modes],
  ["words", "Words", "words", words],
  ["models", "Models", "models", models],
  ["settings", "Settings", "settings", settings],
];

const container = document.getElementById("page");
let leave = null;
let current = "";

export function open(id, detail) {
  const page = PAGES.find(([name]) => name === id);
  if (!page) {
    return;
  }
  leave?.();
  current = id;
  for (const link of document.querySelectorAll("#navigation button")) {
    const active = link.dataset.page === id;
    link.toggleAttribute("aria-current", active);
    if (active) {
      link.setAttribute("aria-current", "page");
    }
  }
  container.replaceChildren();
  container.scrollTop = 0;
  leave = page[3].render(container, { open, detail }) ?? null;
}

function drawNavigation() {
  const list = document.getElementById("navigation");
  list.replaceChildren(
    ...PAGES.map(([id, title, symbol]) =>
      h(
        "li",
        {},
        h("button", { type: "button", dataset: { page: id }, onClick: () => open(id) }, icon(symbol, 19), title),
      ),
    ),
  );
  const actions = [
    ["minimize", "Minimise", "minimize"],
    ["maximize", "Maximise", "maximize"],
    ["hide", "Close (Bolo keeps working next to the clock)", "close"],
  ];
  document.getElementById("window-buttons").replaceChildren(
    ...actions.map(([action, label, symbol]) =>
      h(
        "button",
        {
          type: "button",
          class: action === "hide" ? "close" : "",
          title: label,
          "aria-label": label,
          onClick: () => call("window_action", { action }),
        },
        icon(symbol, 16),
      ),
    ),
  );
}

function speechLine() {
  const speech = state.speech;
  switch (speech.state) {
    case "ready":
      return ["good", `Speech ready on ${deviceName(speech.device)}`];
    case "loading":
      return ["busy", "Loading speech model"];
    case "failed":
      return ["bad", "Speech is not working"];
    case "not_installed":
      return ["bad", "No speech model yet"];
    default:
      return ["idle", "Speech loads when you dictate"];
  }
}

function languageLine() {
  const language = state.language;
  switch (language.state) {
    case "ready":
      return ["good", `Rewriting ready on ${deviceName(language.device)}`];
    case "starting":
      return ["busy", "Loading language model"];
    case "off":
      return ["idle", "Rewriting is off"];
    case "not_installed":
      return ["idle", "No language model yet"];
    case "unavailable":
      return ["bad", "Rewriting is not available"];
    default:
      return ["idle", "Rewriting loads when needed"];
  }
}

function deviceName(name) {
  const short = name.replace(/NVIDIA |GeForce |Laptop GPU|\(TM\)|\(R\)|AMD |Intel /g, "").trim();
  return /Core|Ryzen|Xeon|CPU/.test(name) ? "the CPU" : short || name;
}

function drawStatus() {
  const detail = {
    0: state.speech.message ?? state.speech.notice ?? "",
    1: state.language.message ?? "",
  };
  document.getElementById("rail-status").replaceChildren(
    ...[speechLine(), languageLine()].map(([kind, text], index) =>
      h("p", { class: `lamp ${kind}`, title: detail[index] || text }, text),
    ),
  );
}

function showProblems() {
  for (const problem of state.problems) {
    toast(problem, "problem");
  }
}

await load();
listen();
dress(state.config.interface);
document.getElementById("brand-mark").replaceWith(createMark(30).element);
drawNavigation();
drawStatus();
watch("status", drawStatus);
watch("config", () => dress(state.config.interface));
watch("problems", showProblems);
watch("level", (level) => document.documentElement.style.setProperty("--voice", level.toFixed(3)));
watch("dictation", () => {
  document.documentElement.dataset.stage = state.dictation.stage;
  if (state.dictation.stage !== "recording") {
    document.documentElement.style.setProperty("--voice", 0);
  }
});
on("placed", place);
on("show-page", (id) => id !== current && open(id));
on("drag", (over) => {
  document.getElementById("drop-hint").hidden = !over;
});
const start = new URLSearchParams(location.search);
open(start.get("page") ?? "dictate", Number(start.get("entry")) || undefined);
showProblems();
