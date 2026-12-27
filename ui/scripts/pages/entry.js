// A single transcript: text, times, notes and export.

import { call } from "../bridge.js";
import { clock, confirmAction, fill, h, icon, iconButton, length, toast, when } from "../dom.js";

const FORMATS = [
  ["txt", "Text"],
  ["md", "Markdown"],
  ["srt", "Subtitles"],
  ["json", "JSON"],
];

export async function showEntry(container, id, onBack) {
  let data;
  try {
    data = await call("open_entry", { id });
  } catch (problem) {
    toast(String(problem), "problem");
    onBack();
    return;
  }
  const { entry, segments } = data;
  const isDictation = entry.kind === "dictation";

  async function exportAs(format) {
    try {
      const path = await call("export_entry", { id, format });
      toast(`Saved ${path}`);
      call("reveal", { path });
    } catch (problem) {
      toast(String(problem), "problem");
    }
  }

  async function copy(text) {
    await call("copy_text", { text });
    toast("Copied");
  }

  const facts = [
    when(entry.created_ms),
    entry.duration_ms > 0 && length(entry.duration_ms),
    entry.mode,
    entry.app && `into ${entry.app.replace(/\.exe$/i, "")}`,
    entry.model,
  ].filter(Boolean);

  const exact = entry.raw_text.trim() !== entry.final_text.trim();
  fill(
    container,
    h(
      "div",
      { class: "page-head" },
      iconButton("back", "Back", onBack),
      h("h1", { dir: "auto" }, isDictation ? "Dictation" : entry.title),
      h(
        "div",
        { class: "page-actions" },
        h("button", { type: "button", class: "button", onClick: () => copy(entry.final_text) }, icon("copy", 16), "Copy"),
        iconButton("trash", "Delete", async () => {
          if (await confirmAction("Delete this transcript? This cannot be undone.", "Delete")) {
            await call("delete_entry", { id });
            onBack();
          }
        }),
      ),
    ),
    h("p", { class: "facts" }, facts.join(", ")),
    entry.notice && h("p", { class: "notice" }, entry.notice),
    h(
      "div",
      { class: "export" },
      h("span", {}, "Save as"),
      FORMATS.filter(([format]) => format !== "srt" || segments.length > 0).map(([format, label]) =>
        h("button", { type: "button", class: "button", onClick: () => exportAs(format) }, label),
      ),
    ),
    entry.kind === "meeting" && notes(entry, segments, id, () => showEntry(container, id, onBack)),
    segments.length > 0
      ? h("section", { class: "sheet transcript" }, segments.map(line))
      : h("section", { class: "sheet" }, h("p", { class: "spoken", dir: "auto" }, entry.final_text)),
    exact &&
      isDictation &&
      h("section", { class: "sheet" }, h("h2", {}, "Exact words"), h("p", { class: "spoken", dir: "auto" }, entry.raw_text)),
  );

  function line(segment, index) {
    const newSpeaker = segment.speaker && segment.speaker !== segments[index - 1]?.speaker;
    return h(
      "div",
      { class: `line ${segment.speaker === "Me" ? "mine" : ""}` },
      h("time", {}, clock(segment.start_ms)),
      h("p", { dir: "auto" }, newSpeaker && h("strong", {}, `${segment.speaker}  `), segment.text),
    );
  }
}

function notes(entry, segments, id, redraw) {
  const write = h(
    "button",
    {
      type: "button",
      class: "button",
      disabled: segments.length === 0,
      onClick: async () => {
        write.disabled = true;
        write.textContent = "Writing…";
        try {
          await call("rewrite_notes", { id });
        } catch (problem) {
          toast(String(problem), "problem");
        }
        redraw();
      },
    },
    entry.notes ? "Write again" : "Write notes",
  );
  return h(
    "section",
    { class: "sheet notes" },
    h("div", { class: "sheet-head" }, h("h2", {}, "Notes"), write),
    entry.notes
      ? markdown(entry.notes)
      : h("p", { class: "quiet" }, "No notes yet. The language model can write a summary with decisions and action items."),
  );
}

/** Just enough Markdown for the notes: headings, lists, tasks and bold. */
export function markdown(source) {
  const blocks = [];
  let list = null;
  const inline = (text) =>
    text.split(/(\*\*[^*]+\*\*)/).map((part) => (part.startsWith("**") ? h("strong", {}, part.slice(2, -2)) : part));
  for (const raw of source.split("\n")) {
    const text = raw.trim();
    const item = text.match(/^[-*] (?:\[([ xX])\] )?(.*)$/);
    if (item) {
      if (!list) {
        list = h("ul", {});
        blocks.push(list);
      }
      list.append(h("li", { class: item[1] === undefined ? "" : "task", dir: "auto" }, inline(item[2])));
      continue;
    }
    list = null;
    if (text.startsWith("#")) {
      blocks.push(h("h3", {}, text.replace(/^#+\s*/, "")));
    } else if (text.startsWith(">")) {
      blocks.push(h("p", { class: "notice" }, inline(text.slice(1).trim())));
    } else if (text) {
      blocks.push(h("p", { dir: "auto" }, inline(text)));
    }
  }
  return h("div", { class: "markdown" }, blocks);
}
