import { call } from "../bridge.js";
import { debounce, fill, h, icon, iconButton, keys, length, segmented, toast, when } from "../dom.js";
import { state, watch } from "../store.js";
import { showEntry } from "./entry.js";

const PAGE = 60;

export function render(container, { detail }) {
  let search = "";
  let kind = "";
  let opened = false;

  const list = h("div", { class: "entries" });

  async function draw() {
    const entries = await call("list_history", { search, kind: kind || null, limit: PAGE, offset: 0 });
    if (entries.length === 0) {
      fill(
        list,
        h(
          "div",
          { class: "empty" },
          search || kind
            ? h("p", {}, "Nothing matches that.")
            : h("p", {}, "Nothing here yet. Hold ", keys(state.config.hotkeys.dictate), " in any app and say something."),
        ),
      );
      return;
    }
    fill(list, ...entries.map(item));
    let offset = PAGE;
    if (entries.length === PAGE) {
      const more = h(
        "button",
        {
          type: "button",
          class: "button",
          onClick: async () => {
            const next = await call("list_history", { search, kind: kind || null, limit: PAGE, offset });
            offset += PAGE;
            more.before(...next.map(item));
            more.hidden = next.length < PAGE;
          },
        },
        "Show older",
      );
      list.append(more);
    }
  }

  function item(entry) {
    const isDictation = entry.kind === "dictation";
    return h(
      "article",
      { class: "entry" },
      h(
        "button",
        { type: "button", class: "entry-open", onClick: () => show(entry.id) },
        !isDictation && h("strong", { dir: "auto" }, icon(entry.kind === "meeting" ? "meetings" : "files", 16), entry.title),
        h("span", { class: "entry-text", dir: "auto" }, entry.final_text || "(nothing was said)"),
        h(
          "span",
          { class: "entry-facts" },
          [when(entry.created_ms), isDictation ? entry.mode : length(entry.duration_ms), entry.app.replace(/\.exe$/i, "")]
            .filter(Boolean)
            .join(", "),
        ),
      ),
      iconButton("copy", "Copy", async () => {
        await call("copy_text", { text: entry.final_text });
        toast("Copied");
      }),
    );
  }

  function show(id) {
    opened = true;
    showEntry(container, id, () => {
      opened = false;
      frame();
    });
  }

  function frame() {
    const find = h("input", {
      type: "search",
      placeholder: "Search everything you have said",
      "aria-label": "Search",
      value: search,
      onInput: debounce((event) => {
        search = event.target.value;
        draw();
      }, 160),
    });
    fill(
      container,
      h("div", { class: "page-head" }, h("h1", {}, "History")),
      h(
        "div",
        { class: "tools" },
        h("label", { class: "search" }, icon("search", 17), find),
        segmented(
          "Show",
          [
            ["", "All"],
            ["dictation", "Dictations"],
            ["file", "Files"],
            ["meeting", "Meetings"],
          ],
          kind,
          (value) => {
            kind = value;
            draw();
          },
        ),
      ),
      list,
    );
    draw();
  }

  if (detail) {
    show(detail);
  } else {
    frame();
  }
  return watch("history", () => !opened && draw());
}
