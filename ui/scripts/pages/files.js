import { call } from "../bridge.js";
import { fill, h, icon, iconButton } from "../dom.js";
import { state, watch } from "../store.js";

export function render(container, { open }) {
  const jobs = h("div", { class: "jobs" });
  const clear = h("button", { type: "button", class: "link", onClick: () => call("clear_jobs") }, "Clear finished");

  container.append(
    h("div", { class: "page-head" }, h("h1", {}, "Files")),
    h(
      "section",
      { class: "sheet drop" },
      icon("files", 34),
      h("p", { class: "lead" }, "Drop recordings here"),
      h("p", { class: "quiet" }, "Audio or video, one or many. WhatsApp voice notes work as they are."),
      h("button", { type: "button", class: "button primary", onClick: () => call("pick_files") }, "Choose files"),
    ),
    h("div", { class: "jobs-head" }, clear),
    jobs,
  );

  const TEXT = { waiting: "Waiting", done: "Done", cancelled: "Cancelled" };

  function draw() {
    clear.hidden = !state.jobs.some((job) => !["waiting", "running"].includes(job.state));
    fill(
      jobs,
      ...[...state.jobs].reverse().map((job) =>
        h(
          "article",
          { class: `job ${job.state}` },
          h(
            "div",
            { class: "job-text" },
            h("strong", { title: job.path }, job.name),
            job.state === "running" && h("progress", { max: 1, value: job.progress || undefined, "aria-label": job.name }),
            h("p", { dir: "auto" }, job.message || TEXT[job.state] || ""),
          ),
          job.state === "running" && h("span", { class: "share" }, `${Math.round(job.progress * 100)}%`),
          ["waiting", "running"].includes(job.state) &&
            iconButton("close", "Cancel", () => call("cancel_job", { id: job.id })),
          ["failed", "cancelled"].includes(job.state) &&
            iconButton("retry", "Try again", () => call("retry_job", { id: job.id })),
          job.state === "done" &&
            h("button", { type: "button", class: "button", onClick: () => open("history", job.entry_id) }, "Open"),
        ),
      ),
    );
  }

  draw();
  return watch("jobs", draw);
}
