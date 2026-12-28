import { call } from "../bridge.js";
import { button, day, fill, h, iconButton, length, time } from "../dom.js";
import { state, watch } from "../store.js";
import { showTranscript } from "./transcript.js";

const MOST = 200;
const TEXT = { waiting: "Waiting", done: "Done", cancelled: "Cancelled" };

export function render(container, { open, detail, head }) {
  if (detail) {
    const { id, from } = typeof detail === "object" ? detail : { id: detail, from: "files" };
    return showTranscript(container, id, { head, onBack: () => open(from) });
  }

  const jobs = h("div", { class: "jobs" });
  const list = h("div", { class: "files" });
  const clear = button("Clear finished", () => call("clear_jobs"));
  let entries = null;

  head({ title: "Files", actions: [clear, button("Choose files", () => call("pick_files"), { kind: "primary" })] });
  container.append(jobs, list);

  function job(item) {
    const isActive = ["waiting", "running"].includes(item.state);
    return h(
      "article",
      { class: `job ${item.state}` },
      h(
        "div",
        { class: "job-text" },
        h("strong", { title: item.path }, item.name),
        h("span", { class: item.state === "failed" ? "problem" : "quiet", dir: "auto" }, item.message || TEXT[item.state] || ""),
        item.state === "running" && h("progress", { max: 1, value: item.progress || undefined, "aria-label": item.name }),
      ),
      item.state === "running" && h("span", { class: "share" }, `${Math.round(item.progress * 100)}%`),
      isActive && iconButton("close", "Cancel", () => call("cancel_job", { id: item.id })),
      ["failed", "cancelled"].includes(item.state) && iconButton("retry", "Try again", () => call("retry_job", { id: item.id })),
      item.state === "done" && button("Open", () => open("files", item.entry_id)),
    );
  }

  function draw() {
    clear.hidden = !state.jobs.some((item) => !["waiting", "running"].includes(item.state));
    fill(jobs, [...state.jobs].reverse().map(job));
    drawList();
  }

  function drawList() {
    if (!entries) {
      return;
    }
    // What was just transcribed is above already.
    const shown = new Set(state.jobs.map((item) => item.entry_id));
    const rest = entries.filter((entry) => !shown.has(entry.id));
    fill(
      list,
      entries.length === 0 &&
        state.jobs.length === 0 &&
        h(
          "div",
          { class: "empty" },
          h("h2", {}, "Turn recordings into text"),
          h("p", {}, "Drop audio or video files anywhere on this window, or choose them. WhatsApp voice notes work as they are."),
          button("Choose files", () => call("pick_files")),
        ),
      rest.map((entry) =>
        h(
          "button",
          { type: "button", class: "file", onClick: () => open("files", entry.id) },
          h("strong", { dir: "auto" }, entry.title),
          h("span", { class: "file-text", dir: "auto" }, entry.final_text || "(nothing was said)"),
          h("span", { class: "facts" }, `${day(entry.created_ms)}, ${time(entry.created_ms)} · ${length(entry.duration_ms)}`),
        ),
      ),
    );
  }

  async function load() {
    entries = await call("list_history", { search: "", kind: "file", limit: MOST, offset: 0 });
    drawList();
  }

  draw();
  load();
  const stops = [watch("jobs", draw), watch("history", load)];
  return () => stops.forEach((stop) => stop());
}
