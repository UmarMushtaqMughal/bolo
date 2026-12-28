import { call } from "../bridge.js";
import { fill, h, icon, length, megabytes, toast } from "../dom.js";
import { createMark } from "../mark.js";
import { shortcutButton } from "../shortcut.js";
import { restartAsAdministrator, saveConfig, state, watch } from "../store.js";
import { firstRun } from "./setup.js";

const MARKS = { recording: "listening", transcribing: "working", rewriting: "working", failed: "problem" };
const BUSY = ["starting", "recording", "transcribing", "rewriting"];

export function render(container, { open }) {
  const needsSetup = !state.models.some((model) => model.role === "speech" && model.installed);
  if (needsSetup && !state.config.speech.model.includes(".")) {
    return firstRun(container, () => open("dictate"));
  }

  const mark = createMark(168);
  const headline = h("h1", { class: "headline" });
  const detail = h("p", { class: "detail", dir: "auto" });
  const button = h(
    "button",
    { type: "button", class: "speak", "aria-label": "Start or stop dictation", onClick: () => call("toggle_dictation") },
    mark.element,
  );
  const modes = h("div", { class: "chips", role: "radiogroup", "aria-label": "Mode" });
  const notes = h("div", { class: "hints" });
  const arriving = h("p", {});
  const result = h("section", { class: "sheet result" });
  const summary = h("p", { class: "summary" });

  container.append(
    h("section", { class: "hero" }, h("div", { class: "hero-text" }, headline, detail, modes), button),
    notes,
    result,
    summary,
  );

  function drawStage() {
    const { stage, message, hands_free: handsFree } = state.dictation;
    mark.setState(MARKS[stage] ?? "idle");
    button.classList.toggle("live", stage === "recording");
    const hold = state.config.hotkeys.behavior !== "toggle";
    switch (stage) {
      case "starting":
        fill(headline, "Opening the microphone");
        detail.textContent = "";
        break;
      case "recording":
        fill(headline, "Listening");
        detail.textContent =
          state.preview || (handsFree ? "Press the shortcut again when you are done." : "Let go when you are done.");
        break;
      case "transcribing":
        fill(headline, "Writing it down");
        detail.textContent = message || state.preview;
        break;
      case "rewriting":
        fill(headline, "Polishing");
        detail.textContent = state.preview;
        break;
      case "failed":
        fill(headline, "That did not work");
        detail.textContent = message;
        break;
      default:
        fill(headline, hold ? "Hold " : "Press ", shortcutButton("dictate"), " and speak");
        detail.textContent =
          stage === "dismissed" && message
            ? message
            : "Roman Urdu, English, or both at once. The text appears wherever your cursor is.";
    }
  }

  function drawModes() {
    fill(
      modes,
      ...state.config.modes.map((mode) =>
        h(
          "button",
          {
            type: "button",
            role: "radio",
            "aria-checked": String(mode.id === state.config.active_mode),
            title: mode.description,
            onClick: () => saveConfig((config) => (config.active_mode = mode.id)).catch(() => {}),
          },
          mode.name,
        ),
      ),
    );
  }

  function drawArriving() {
    const download = state.install;
    if (!download) {
      return;
    }
    const isLanguage = state.models.some((model) => model.id === download.wanted && model.role === "language");
    arriving.textContent = `Still downloading ${download.name}, ${megabytes(download.received)} of ${megabytes(download.total)}. ${
      isLanguage ? "Until it is there, you get your exact words." : ""
    }`;
  }

  /** Why something does not work, or not as fast as usual. */
  function drawNotes() {
    const program = state.out_of_reach;
    drawArriving();
    fill(
      notes,
      state.install && arriving,
      program &&
        h(
          "p",
          {},
          `The key does nothing while ${program} is in front, because ${program} runs as administrator. `,
          h("button", { type: "button", class: "link", onClick: restartAsAdministrator }, "Restart Bolo as administrator"),
        ),
      state.speech.notice && h("p", {}, state.speech.notice),
    );
  }

  function drawResult() {
    const entry = state.last;
    if (!entry) {
      fill(result, h("p", { class: "quiet" }, "Your last dictation will be shown here."));
      return;
    }
    const text = h("p", { class: "spoken", dir: "auto" }, entry.final_text);
    const differs = entry.raw_text.trim() !== entry.final_text.trim();
    let exact = false;
    const swap = h(
      "button",
      {
        type: "button",
        class: "link",
        onClick: () => {
          exact = !exact;
          text.textContent = exact ? entry.raw_text : entry.final_text;
          swap.textContent = exact ? "Show the result" : "Show exact words";
        },
      },
      "Show exact words",
    );
    const waited = entry.speech_ms + entry.rewrite_ms;
    fill(
      result,
      text,
      entry.notice && h("p", { class: "notice" }, entry.notice),
      h(
        "div",
        { class: "result-foot" },
        h(
          "span",
          { class: "quiet" },
          [entry.mode, entry.app && `into ${entry.app.replace(/\.exe$/i, "")}`, waited > 0 && `ready in ${(waited / 1000).toFixed(1)} s`]
            .filter(Boolean)
            .join(", "),
        ),
        differs && swap,
        h(
          "button",
          {
            type: "button",
            class: "button",
            onClick: async () => {
              await call("copy_text", { text: text.textContent });
              toast("Copied");
            },
          },
          icon("copy", 16),
          "Copy",
        ),
      ),
    );
  }

  async function drawSummary() {
    const statistics = await call("statistics");
    if (statistics.dictations === 0) {
      fill(summary);
      return;
    }
    // Most people type about 40 words a minute.
    const saved = Math.max(0, (statistics.words / 40) * 60_000 - statistics.spoken_ms);
    const parts = [`${statistics.words.toLocaleString()} words dictated so far`];
    if (saved > 60_000) {
      parts.push(`about ${length(saved)} faster than typing them`);
    }
    if (statistics.median_wait_ms > 0) {
      parts.push(`usually ready ${(statistics.median_wait_ms / 1000).toFixed(1)} s after you stop`);
    }
    fill(summary, `${parts.join(", ")}.`);
  }

  async function findLast() {
    if (!state.last) {
      [state.last = null] = await call("list_history", { search: "", kind: "dictation", limit: 1, offset: 0 });
      drawResult();
    }
  }

  drawStage();
  drawModes();
  drawNotes();
  drawResult();
  drawSummary();
  findLast();

  const stops = [
    watch("dictation", drawStage),
    watch("preview", () => BUSY.includes(state.dictation.stage) && drawStage()),
    watch("level", (level) => mark.setLevel(level)),
    watch("out-of-reach", drawNotes),
    // Several times a second, so the buttons next to it stay where they are.
    watch("install", () => (Boolean(state.install) === notes.contains(arriving) ? drawArriving() : drawNotes())),
    watch("status", drawNotes),
    watch("config", () => {
      drawModes();
      drawStage();
    }),
    watch("history", () => {
      drawResult();
      drawSummary();
    }),
  ];
  return () => stops.forEach((stop) => stop());
}
