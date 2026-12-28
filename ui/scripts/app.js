import { call, on } from "./bridge.js";
import { clock, fill, h, icon, iconButton, toast } from "./dom.js";
import { createMark } from "./mark.js";
import { load, listen, state, watch } from "./store.js";
import { dress } from "./theme.js";
import * as dictate from "./pages/dictate.js";
import * as files from "./pages/files.js";
import * as history from "./pages/history.js";
import * as meetings from "./pages/meetings.js";
import * as modes from "./pages/modes.js";
import * as settings from "./pages/settings.js";
import * as words from "./pages/words.js";

/** The order is that of Ctrl+1 to Ctrl+6. A gap stands between two groups. */
const PAGES = [
  ["dictate", "Dictate", "speak", dictate],
  ["meetings", "Meetings", "meetings", meetings],
  ["files", "Files", "files", files],
  ["history", "History", "history", history],
  null,
  ["modes", "Modes", "modes", modes],
  ["words", "Vocabulary", "words", words],
];

const container = document.getElementById("page");
const heading = document.getElementById("head");
const navigation = document.getElementById("navigation");
const foot = document.getElementById("side-foot");
let leave = null;
let current = "";
/** Where "Back" in the settings leads. */
let before = "dictate";
let elapsed = 0;

/** The line at the top of a page: where one is, and what can be done here. */
function head({ title, back, actions = [] }) {
  fill(
    heading,
    back && iconButton("back", "Back", back),
    typeof title === "string" ? h("h1", { dir: "auto" }, title) : title,
    h("div", { class: "head-actions" }, actions),
  );
}

export function open(id, detail) {
  document.querySelectorAll(".menu:popover-open").forEach((menu) => menu.hidePopover());
  if (id === "models") {
    return open("settings", "models");
  }
  if (id === "history" && Number.isInteger(detail)) {
    return open("meetings", { id: detail, from: "history" });
  }
  if (id !== "settings" && !PAGES.some((page) => page && page[0] === id)) {
    return open("dictate");
  }
  if (id === "settings") {
    before = current === "settings" ? before : current || "dictate";
  }
  leave?.();
  current = id;
  container.replaceChildren();
  container.className = `page-${id}`;
  container.scrollTop = 0;
  const page = id === "settings" ? settings : PAGES.find((entry) => entry?.[0] === id)[3];
  if (id === "settings" && !settings.SECTIONS.some(([key]) => key === detail)) {
    detail = settings.SECTIONS[0][0];
  }
  drawNavigation(detail);
  leave = page.render(container, { open, detail, head }) ?? null;
}

function link(label, isCurrent, onClick, symbol) {
  return h(
    "li",
    {},
    h("button", { type: "button", "aria-current": isCurrent ? "page" : undefined, onClick }, symbol && icon(symbol, 17), label),
  );
}

function drawNavigation(section) {
  if (current === "settings") {
    fill(
      navigation,
      h("ul", {}, link("Back", false, () => open(before), "back")),
      h(
        "ul",
        { class: "sections" },
        settings.SECTIONS.map(([id, title]) => link(title, id === section, () => open("settings", id))),
      ),
    );
  } else {
    fill(
      navigation,
      h(
        "ul",
        {},
        PAGES.map((page) =>
          page ? link([page[1], badge(page[0])], page[0] === current, () => open(page[0]), page[2]) : h("li", { class: "gap" }),
        ),
      ),
    );
  }
  drawFoot();
}

/** How far the work on files or a meeting is. */
function progressOf(page) {
  if (page === "files") {
    return state.jobs.find((job) => job.state === "running")?.progress;
  }
  if (page === "meetings" && state.meeting.work.state === "working") {
    return state.meeting.work.share;
  }
  return undefined;
}

function badge(page) {
  const share = progressOf(page);
  return h("span", { class: "badge", dataset: { badge: page } }, share === undefined ? "" : `${Math.round(share * 100)}%`);
}

function drawBadges() {
  for (const place of navigation.querySelectorAll("[data-badge]")) {
    const share = progressOf(place.dataset.badge);
    place.textContent = share === undefined ? "" : `${Math.round(share * 100)}%`;
  }
}

const deviceName = (name) => {
  const short = name.replace(/NVIDIA |GeForce |Laptop GPU|\(TM\)|\(R\)|AMD |Intel /g, "").trim();
  return /Core|Ryzen|Xeon|CPU/.test(name) ? "the processor" : short || name;
};

/** One line about both models. What needs attention comes first. */
function status() {
  const { speech, language } = state;
  if (speech.state === "failed") {
    return ["bad", "Speech is not working", speech.message];
  }
  if (speech.state === "not_installed") {
    return ["bad", "No speech model yet"];
  }
  if (speech.state === "loading") {
    return ["busy", "Loading speech model"];
  }
  if (language.state === "unavailable") {
    return ["bad", "Rewriting is not available", language.message];
  }
  if (language.state === "starting") {
    return ["busy", "Loading language model"];
  }
  if (speech.state === "ready") {
    const device = deviceName(speech.device);
    const writes = language.state === "ready" ? `Rewriting: ${language.model} on ${deviceName(language.device)}.` : "Rewriting loads when it is needed.";
    return ["good", "Ready", speech.notice ?? `Speech: ${speech.model} on ${device}. ${writes}`];
  }
  return ["idle", "Loads when you dictate"];
}

function drawFoot() {
  const [kind, text, detail] = status();
  fill(
    foot,
    state.meeting.recording &&
      h(
        "button",
        { type: "button", class: "on-air", title: "To the meeting", onClick: () => open("meetings") },
        "Recording",
        h("time", { id: "on-air" }, clock(elapsed * 1000)),
      ),
    h(
      "button",
      {
        type: "button",
        class: `lamp ${kind}`,
        title: detail ?? text,
        onClick: () => open("settings", kind === "bad" ? "models" : "speech"),
      },
      text,
    ),
    current !== "settings" && h("ul", {}, link("Settings", false, () => open("settings"), "settings")),
  );
}

function drawWindowButtons() {
  const actions = [
    ["minimize", "Minimise", "minimize"],
    ["maximize", "Maximise", "maximize"],
    ["hide", "Close (Bolo keeps working next to the clock)", "close"],
  ];
  fill(
    document.getElementById("window-buttons"),
    actions.map(([action, label, symbol]) =>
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

function showProblems() {
  for (const problem of state.problems) {
    toast(problem, "problem");
  }
}

window.addEventListener("keydown", (event) => {
  if (!event.ctrlKey || event.altKey || event.shiftKey || event.metaKey) {
    return;
  }
  const page = PAGES.filter(Boolean)[Number(event.key) - 1];
  if (page) {
    open(page[0]);
  } else if (event.key === ",") {
    open("settings");
  } else {
    return;
  }
  event.preventDefault();
});

await load();
listen();
dress(state.config.interface);
document.getElementById("brand-mark").replaceWith(createMark(20));
drawWindowButtons();
watch("status", drawFoot);
watch("jobs", drawBadges);
watch("meeting", () => {
  drawBadges();
  drawFoot();
});
watch("meeting-level", ({ seconds }) => {
  elapsed = seconds;
  const place = document.getElementById("on-air");
  if (place) {
    place.textContent = clock(seconds * 1000);
  }
});
watch("config", () => dress(state.config.interface));
watch("problems", showProblems);
on("show-page", (id) => id !== current && open(id));
on("drag", (over) => {
  document.getElementById("drop-hint").hidden = !over;
});
const start = new URLSearchParams(location.search);
open(start.get("page") ?? "dictate", start.get("section") ?? (Number(start.get("entry")) || undefined));
showProblems();
