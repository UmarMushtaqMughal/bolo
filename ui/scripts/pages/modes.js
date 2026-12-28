import { call } from "../bridge.js";
import { button, confirmAction, fill, h, iconButton, openMenu, segmented, select, toast, toggle } from "../dom.js";
import { configSaved, saveConfig, state, watch } from "../store.js";

const KINDS = [
  ["raw", "Exact words"],
  ["fix", "Fix"],
  ["rewrite", "Rewrite"],
];

const KIND_TEXT = {
  raw: "Inserts what was heard. The language model is never used.",
  fix: "Adds punctuation and capitals and corrects the spelling. Every word stays as you said it.",
  rewrite: "Reshapes the text. If a number or a “not” got lost or was made up, your exact words are used instead.",
};

const SAMPLES = {
  clean: "um kal subah 10 baje client ke sath meeting hai to to laptop saath le aana",
  email: "ahmed ko likho ke kal ka demo postpone kar dein next monday 11 baje rakh lein",
  chat: "haan yaar main 10 minute mein pohanch raha hoon tum log shuru karo",
  commit: "user table mein email column pe index add kiya query bohat slow thi",
  markdown: "project plan first design the schema second write the api third test on staging",
  english: "mera laptop kal se on nahi ho raha pata nahi battery ka masla hai ya charger ka",
  edit: "is ko thora short kar do",
  agent:
    "login page pe jab password galat ho to error message nahi dikhta sirf page reload ho jata hai usko fix karo inline error dikhao aur api ko mat chherna aur ek test bhi likho",
};

/** What makes a mode what it is. Its name and its apps do not. */
const ESSENCE = ["kind", "prompt", "examples", "context", "keep_language"];

export function render(container, { head }) {
  let selected = state.config.active_mode;
  /** The modes as they came with Bolo, by id. */
  const originals = new Map();
  const list = h("ul", { class: "mode-list" });
  const editor = h("section", { class: "editor" });

  head({ title: "Modes", actions: [button("New mode", add, { symbol: "plus" })] });
  container.append(list, editor);

  const mode = () => state.config.modes.find((candidate) => candidate.id === selected);
  const isActive = () => selected === state.config.active_mode;

  function isChanged(item) {
    const original = originals.get(item.id);
    return Boolean(original) && ESSENCE.some((field) => JSON.stringify(item[field]) !== JSON.stringify(original[field]));
  }

  function change(edit, id = selected) {
    return saveConfig((config) => {
      const item = config.modes.find((candidate) => candidate.id === id);
      if (item) {
        edit(item, config);
      }
    });
  }

  // Collect all fields, not just the last keystroke. Capture the mode ID at
  // edit time so a rapid switch cannot apply a pending prompt to another mode.
  const edits = new Map();
  let timer;
  function stage(id, field, value) {
    if (!edits.has(id)) {
      edits.set(id, {});
    }
    edits.get(id)[field] = value;
    clearTimeout(timer);
    timer = setTimeout(flush, 450);
  }

  function flush() {
    clearTimeout(timer);
    for (const [id, patch] of edits) {
      change((item) => Object.assign(item, patch), id).catch(() => {});
    }
    edits.clear();
    return configSaved();
  }

  // Keep the buttons in place while saving, so a blur before a click does
  // not detach the button the user is trying to press.
  function drawList() {
    const items = state.config.modes;
    const rows = [...list.children];
    if (items.length !== rows.length || items.some((item, index) => rows[index].dataset.mode !== item.id)) {
      fill(
        list,
        items.map(({ id }) =>
          h(
            "li",
            { dataset: { mode: id } },
            h("button", {
              type: "button",
              onClick: async () => {
                await flush();
                selected = id;
                drawList();
                drawEditor();
              },
            }),
          ),
        ),
      );
    }
    items.forEach((item, index) => {
      const pick = list.children[index].firstElementChild;
      pick.setAttribute("aria-current", String(item.id === selected));
      fill(
        pick,
        h("span", { dir: "auto" }, item.name),
        item.id === state.config.active_mode && h("span", { class: "in-use" }, "In use"),
      );
    });
    drawState();
  }

  async function add() {
    await flush();
    const id = `custom-${Date.now().toString(36)}`;
    await saveConfig((config) => {
      config.modes.push({
        id,
        name: "New mode",
        description: "",
        kind: "rewrite",
        prompt: "You rewrite dictated text. Keep every fact, name and number.",
        examples: [],
        context: "none",
        keep_language: true,
        apps: [],
      });
    });
    selected = id;
    drawList();
    await drawEditor();
    editor.querySelector("input")?.select();
  }

  const stateLine = h("p", { class: "mode-state" });

  /** Whether a mode still does what its name says. It is easy to change one by
      accident, and hard to find out why it behaves differently. */
  function drawState() {
    const current = mode();
    if (!current) {
      return;
    }
    fill(
      stateLine,
      isChanged(current) && [
        h("span", {}, "You have changed this mode. "),
        h("button", { type: "button", class: "link", onClick: reset }, "Put the original back"),
      ],
    );
  }

  async function reset() {
    await flush();
    const original = originals.get(selected);
    if (await confirmAction(`Put "${original.name}" back to how it came with Bolo?`, "Put back")) {
      await change((item) => Object.assign(item, original, { apps: item.apps }));
      drawEditor();
    }
  }

  async function remove() {
    await flush();
    if (await confirmAction(`Delete the mode "${mode().name}"?`, "Delete")) {
      await saveConfig((config) => {
        config.modes = config.modes.filter((item) => item.id !== selected);
        if (config.active_mode === selected) {
          config.active_mode = config.modes[0].id;
        }
      });
      selected = state.config.active_mode;
      drawList();
      drawEditor();
    }
  }

  async function drawEditor() {
    const current = mode();
    if (!current) {
      selected = state.config.modes[0].id;
      drawEditor();
      return;
    }
    if (!originals.has(current.id)) {
      originals.set(current.id, await call("default_mode", { id: current.id }));
      if (selected !== current.id) {
        return;
      }
    }
    const isRaw = current.kind === "raw";
    const save = (field, value) => stage(current.id, field, value);
    const field = (label, control, hint) =>
      h("label", { class: "field" }, h("span", {}, label), control, hint && h("small", {}, hint));

    fill(
      editor,
      h(
        "div",
        { class: "editor-head" },
        h("input", {
          class: "title-input",
          type: "text",
          value: current.name,
          "aria-label": "Name",
          maxLength: 40,
          dir: "auto",
          onInput: (event) => save("name", event.target.value.trim() || "Untitled"),
        }),
        button(
          isActive() ? "In use" : "Use this mode",
          async () => {
            await flush();
            await change((item, config) => (config.active_mode = item.id), current.id);
            drawEditor();
          },
          { disabled: isActive(), kind: isActive() ? "" : "primary" },
        ),
        state.config.modes.length > 1 &&
          iconButton("more", "More", (event) =>
            openMenu(event.currentTarget, [{ label: "Delete this mode", symbol: "trash", danger: true, action: remove }], { end: true }),
          ),
      ),
      stateLine,
      h(
        "div",
        { class: "field" },
        h("span", {}, "What it does"),
        segmented("What it does", KINDS, current.kind, async (kind) => {
          await flush();
          change((item) => {
            item.kind = kind;
            if (kind !== "raw" && !item.prompt) {
              item.prompt = "You tidy dictated text. Keep the wording and the language.";
            }
          }).then(drawEditor);
        }),
        h("small", {}, KIND_TEXT[current.kind]),
      ),
      !isRaw &&
        field(
          "Instructions for the language model",
          h("textarea", {
            class: "long",
            value: current.prompt,
            spellcheck: false,
            onInput: (event) => save("prompt", event.target.value),
          }),
        ),
      !isRaw && examples(current),
      h(
        "details",
        { class: "fold" },
        h("summary", {}, "Description, context and apps"),
        h(
          "div",
          { class: "fold-body" },
          field(
            "Description",
            h("input", {
              type: "text",
              value: current.description,
              onInput: (event) => save("description", event.target.value),
            }),
          ),
          !isRaw &&
            field(
              "Also give the language model",
              select(
                "Also give the language model",
                [
                  ["none", "Nothing else"],
                  ["selection", "The text selected in the app"],
                  ["clipboard", "The text on the clipboard"],
                ],
                current.context,
                (value) => change((item) => (item.context = value)),
              ),
            ),
          field(
            "Switch to this mode in these apps",
            h("input", {
              type: "text",
              value: current.apps.join(", "),
              placeholder: current.id === "agent" ? "cursor.exe, windowsterminal.exe" : "slack.exe, teams.exe",
              onInput: (event) =>
                save("apps", event.target.value.split(",").map((name) => name.trim()).filter(Boolean)),
            }),
            "Program names, separated by commas.",
          ),
          current.kind === "rewrite" &&
            h(
              "div",
              { class: "field inline" },
              h("span", {}, "Write in the language I spoke"),
              toggle("Write in the language I spoke", current.keep_language, (value) =>
                change((item) => (item.keep_language = value)).catch(drawEditor),
              ),
            ),
        ),
      ),
      !isRaw && trial(current),
    );
    drawState();
  }

  function examples(current) {
    const box = h("div", { class: "examples" });
    const count = h("span", { class: "count" }, current.examples.length);
    const update = () => {
      const pairs = [...box.querySelectorAll(".example")].map((pair) => {
        const [spoken, written] = pair.querySelectorAll("textarea");
        return { spoken: spoken.value, written: written.value };
      });
      const kept = pairs.filter((pair) => pair.spoken.trim() && pair.written.trim());
      count.textContent = kept.length;
      stage(current.id, "examples", kept);
    };
    const pair = (example) => {
      const side = (label, value) =>
        h("label", { class: "field" }, h("small", {}, label), h("textarea", { rows: 2, value, dir: "auto", spellcheck: false, onInput: update }));
      const element = h(
        "div",
        { class: "example" },
        side("You say", example.spoken),
        side("You get", example.written),
        iconButton("close", "Remove example", () => {
          element.remove();
          update();
        }),
      );
      return element;
    };
    box.append(...current.examples.map(pair));
    return h(
      "details",
      { class: "fold" },
      h("summary", {}, "Examples ", count),
      h(
        "div",
        { class: "fold-body" },
        h("small", {}, "Two or three good examples teach a small model more than long instructions."),
        box,
        button("Add an example", () => box.append(pair({ spoken: "", written: "" })), { symbol: "plus" }),
      ),
    );
  }

  function trial(current) {
    const input = h("textarea", {
      rows: 2,
      value: SAMPLES[current.id] ?? "kal ki meeting 3 baje hai please sab ko bata dena",
      "aria-label": "Text to try",
      spellcheck: false,
      dir: "auto",
    });
    const output = h("div", { class: "trial-output" });
    const run = button("Run", async () => {
      run.disabled = true;
      await flush();
      const saved = state.config.modes.find((candidate) => candidate.id === current.id);
      fill(output, h("p", { class: "quiet" }, "Working…"));
      const context =
        saved.context === "none" ? null : "Assalam o alaikum, main kal subah das baje tak office pohanch jaunga, phir hum report dekh lein ge.";
      try {
        const result = await call("try_mode", { mode: saved, text: input.value, context });
        fill(
          output,
          h("p", { class: "reading", dir: "auto" }, result.text),
          h("p", { class: result.notice ? "notice" : "facts" }, result.notice || `Ready in ${(result.rewrite_ms / 1000).toFixed(1)} s`),
        );
      } catch (problem) {
        fill(output);
        toast(String(problem), "problem");
      }
      run.disabled = false;
    });
    return h("section", { class: "trial" }, h("div", { class: "trial-head" }, h("h2", {}, "Try it"), run), input, output);
  }

  drawList();
  drawEditor();
  const stopWatching = watch("config", drawList);
  return () => {
    stopWatching();
    flush();
  };
}
