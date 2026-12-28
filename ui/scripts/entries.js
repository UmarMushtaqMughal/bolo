// What has been said, newest first and grouped by day. A dictation opens in its
// place; a file or a meeting has a page of its own.

import { call } from "./bridge.js";
import { button, confirmAction, day, fill, glance, h, icon, iconButton, length, openMenu, program, time, toast } from "./dom.js";
import { deleteEntry } from "./store.js";

const FORMATS = [
  ["md", "Markdown"],
  ["txt", "Text"],
  ["srt", "Subtitles"],
  ["json", "JSON"],
];

export function exportButton(id, timed = false) {
  return button("Save as", (event) =>
    openMenu(
      event.currentTarget,
      FORMATS.filter(([format]) => format !== "srt" || timed).map(([format, label]) => ({
        label,
        hint: `.${format}`,
        action: async () => {
          try {
            const path = await call("export_entry", { id, format });
            toast(`Saved ${path}`);
            await call("reveal", { path });
          } catch (problem) {
            toast(String(problem), "problem");
          }
        },
      })),
      { end: true },
    ),
  );
}

export async function copy(text, note = "Copied") {
  await call("copy_text", { text });
  toast(note);
}

/** `open` leads to another page, `from` is the page this list is on. */
export function entryList({ open, from }) {
  const element = h("div", { class: "entries" });
  let lastDay = "";

  function dictation(entry) {
    const more = h("div", { class: "entry-more", hidden: true });
    const line = h(
      "button",
      {
        type: "button",
        class: "entry-line",
        "aria-expanded": "false",
        onClick: () => {
          const isOpen = more.hidden;
          more.hidden = !isOpen;
          line.setAttribute("aria-expanded", String(isOpen));
          article.classList.toggle("open", isOpen);
          if (isOpen) {
            fill(more, details(entry));
          }
        },
      },
      h("time", {}, time(entry.created_ms)),
      h("span", { class: "entry-text", dir: "auto" }, glance(entry.final_text) || "(nothing was said)"),
      h("span", { class: "entry-facts" }, [entry.mode, program(entry.app)].filter(Boolean).join(" · ")),
    );
    const article = h("article", { class: "entry" }, line, iconButton("copy", "Copy", () => copy(entry.final_text)), more);
    return article;
  }

  function details(entry) {
    const differs = entry.raw_text.trim() !== entry.final_text.trim();
    const waited = entry.speech_ms + entry.rewrite_ms;
    return [
      h("p", { class: "reading", dir: "auto" }, entry.final_text),
      entry.notice && h("p", { class: "notice" }, entry.notice),
      differs && h("div", { class: "said" }, h("h3", {}, "You said"), h("p", { class: "reading", dir: "auto" }, entry.raw_text)),
      h(
        "div",
        { class: "entry-foot" },
        button("Copy", () => copy(entry.final_text), { symbol: "copy" }),
        differs && button("Copy original", () => copy(entry.raw_text)),
        exportButton(entry.id),
        button(
          "Delete",
          async () => {
            if (await confirmAction("Delete this dictation? This cannot be undone.", "Delete")) {
              await deleteEntry(entry.id).catch((problem) => toast(String(problem), "problem"));
            }
          },
          { kind: "danger" },
        ),
        h(
          "span",
          { class: "facts" },
          [entry.duration_ms > 0 && `${length(entry.duration_ms)} of speech`, waited > 0 && `ready in ${(waited / 1000).toFixed(1)} s`, entry.model]
            .filter(Boolean)
            .join(" · "),
        ),
      ),
    ];
  }

  function recording(entry) {
    const page = entry.kind === "meeting" ? "meetings" : "files";
    return h(
      "article",
      { class: "entry" },
      h(
        "button",
        { type: "button", class: "entry-line", onClick: () => open(page, { id: entry.id, from }) },
        h("time", {}, time(entry.created_ms)),
        h("span", { class: "entry-text", dir: "auto" }, icon(page, 15), h("strong", {}, entry.title), entry.final_text),
        h("span", { class: "entry-facts" }, length(entry.duration_ms)),
      ),
      iconButton("open", "Open", () => open(page, { id: entry.id, from })),
    );
  }

  return {
    element,
    clear() {
      lastDay = "";
      element.replaceChildren();
    },
    add(entries) {
      for (const entry of entries) {
        const thisDay = day(entry.created_ms);
        if (thisDay !== lastDay) {
          lastDay = thisDay;
          element.append(h("h2", { class: "day" }, thisDay));
        }
        element.append(entry.kind === "dictation" ? dictation(entry) : recording(entry));
      }
    },
  };
}
