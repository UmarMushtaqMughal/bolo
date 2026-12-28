import { call } from "../bridge.js";
import { button, debounce, h, icon, keys, segmented } from "../dom.js";
import { entryList } from "../entries.js";
import { state, watch } from "../store.js";

const PAGE = 60;

/** Kept while the program runs, so that "Back" leads to the same list. */
let search = "";
let kind = "";

export function render(container, { open, head }) {
  const list = entryList({ open, from: "history" });
  const older = button("Show older", more);
  let offset = 0;
  /** Only the newest request may draw. */
  let turn = 0;

  const field = h("input", {
    type: "search",
    placeholder: "Search everything you have said",
    "aria-label": "Search",
    value: search,
    onInput: debounce((event) => {
      search = event.target.value;
      draw();
    }, 160),
  });

  head({ title: "History" });
  container.append(
    h(
      "div",
      { class: "tools" },
      h("label", { class: "search" }, icon("search", 15), field),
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
    list.element,
    older,
  );

  const page = (from) => call("list_history", { search, kind: kind || null, limit: PAGE, offset: from });

  async function draw() {
    const mine = (turn += 1);
    const entries = await page(0);
    if (mine !== turn) {
      return;
    }
    offset = PAGE;
    older.hidden = entries.length < PAGE;
    list.clear();
    list.add(entries);
    if (entries.length === 0) {
      list.element.append(
        h(
          "div",
          { class: "empty" },
          search || kind
            ? h("p", {}, "Nothing matches that.")
            : [h("h2", {}, "Nothing here yet"), h("p", {}, "Hold ", keys(state.config.hotkeys.dictate), " in any app and say something.")],
        ),
      );
    }
  }

  async function more() {
    const next = await page(offset);
    offset += PAGE;
    older.hidden = next.length < PAGE;
    list.add(next);
  }

  function onKey(event) {
    if (event.ctrlKey && event.key.toLowerCase() === "f") {
      event.preventDefault();
      field.select();
    }
  }

  draw();
  window.addEventListener("keydown", onKey);
  const stop = watch("history", draw);
  return () => {
    window.removeEventListener("keydown", onKey);
    stop();
  };
}
