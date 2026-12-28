import { call } from "../bridge.js";
import { confirmAction, debounce, fill, h, icon, iconButton, segmented, toast, toggle } from "../dom.js";
import { saveConfig, state, watch } from "../store.js";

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
};

export function render(container) {
  let selected = state.config.active_mode;
  const list = h("ul", { class: "mode-list" });
  const editor = h("section", { class: "sheet editor" });

  container.append(
    h(
      "div",
      { class: "page-head" },
      h("h1", {}, "Modes"),
      h(
        "div",
        { class: "page-actions" },
        h("button", { type: "button", class: "button", onClick: add }, icon("plus", 16), "New mode"),
      ),
    ),
    h("div", { class: "split" }, list, editor),
  );

  const mode = () => state.config.modes.find((candidate) => candidate.id === selected);

  function change(edit) {
    return saveConfig((config) => edit(config.modes.find((candidate) => candidate.id === selected), config));
  }
  const save = debounce((edit) => change(edit).then(drawList).catch(() => {}), 500);

  function drawList() {
    fill(
      list,
      ...state.config.modes.map((item) =>
        h(
          "li",
          {},
          h(
            "button",
            {
              type: "button",
              "aria-current": item.id === selected ? "true" : undefined,
              onClick: () => {
                selected = item.id;
                drawList();
                drawEditor();
              },
            },
            h("strong", {}, item.name, item.id === state.config.active_mode && h("em", {}, "in use")),
            h("span", {}, item.description),
          ),
        ),
      ),
    );
  }

  async function add() {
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
    drawEditor();
    editor.querySelector("input")?.select();
  }

  async function drawEditor() {
    const current = mode();
    if (!current) {
      selected = state.config.modes[0].id;
      drawEditor();
      return;
    }
    const original = await call("default_mode", { id: current.id });
    const isRaw = current.kind === "raw";

    const field = (label, control, hint) =>
      h("label", { class: "field" }, h("span", {}, label), control, hint && h("small", {}, hint));

    const kindText = h("p", { class: "quiet" }, KIND_TEXT[current.kind]);
    fill(
      editor,
      h(
        "div",
        { class: "sheet-head" },
        h("input", {
          class: "title-input",
          type: "text",
          value: current.name,
          "aria-label": "Name",
          maxLength: 40,
          onInput: (event) => save((item) => (item.name = event.target.value.trim() || "Untitled")),
        }),
        h(
          "button",
          {
            type: "button",
            class: "button",
            disabled: current.id === state.config.active_mode,
            onClick: () => change((_, config) => (config.active_mode = selected)).then(() => {
              drawList();
              drawEditor();
            }),
          },
          current.id === state.config.active_mode ? "In use" : "Use this mode",
        ),
      ),
      field(
        "Description",
        h("input", {
          type: "text",
          value: current.description,
          onInput: (event) => save((item) => (item.description = event.target.value)),
        }),
      ),
      h(
        "div",
        { class: "field" },
        h("span", {}, "What it does"),
        segmented("What it does", KINDS, current.kind, (kind) => {
          change((item) => {
            item.kind = kind;
            if (kind !== "raw" && !item.prompt) {
              item.prompt = "You tidy dictated text. Keep the wording and the language.";
            }
          }).then(drawEditor);
        }),
        kindText,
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
      !isRaw &&
        field(
          "Instructions for the language model",
          h("textarea", {
            class: "long",
            value: current.prompt,
            spellcheck: false,
            onInput: (event) => save((item) => (item.prompt = event.target.value)),
          }),
        ),
      !isRaw && examples(current),
      !isRaw &&
        field(
          "Also give it",
          h(
            "select",
            {
              onChange: (event) => change((item) => (item.context = event.target.value)),
            },
            [
              ["none", "Nothing else"],
              ["selection", "The text selected in the app"],
              ["clipboard", "The text on the clipboard"],
            ].map(([value, label]) => h("option", { value, selected: value === current.context }, label)),
          ),
        ),
      field(
        "Switch to this mode in these apps",
        h("input", {
          type: "text",
          value: current.apps.join(", "),
          placeholder: "slack.exe, teams.exe",
          onInput: (event) =>
            save((item) => (item.apps = event.target.value.split(",").map((name) => name.trim()).filter(Boolean))),
        }),
        "Program names, separated by commas.",
      ),
      !isRaw && trial(current),
      h(
        "div",
        { class: "editor-foot" },
        original &&
          h(
            "button",
            {
              type: "button",
              class: "link",
              onClick: async () => {
                if (await confirmAction(`Put "${original.name}" back to how it came with Bolo?`, "Reset")) {
                  await change((item) => Object.assign(item, original));
                  drawList();
                  drawEditor();
                }
              },
            },
            "Reset to original",
          ),
        state.config.modes.length > 1 &&
          h(
            "button",
            {
              type: "button",
              class: "link danger",
              onClick: async () => {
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
              },
            },
            "Delete mode",
          ),
      ),
    );
  }

  function examples(current) {
    const box = h("div", { class: "examples" });
    const update = debounce(() => {
      const pairs = [...box.querySelectorAll(".example")].map((pair) => {
        const [spoken, written] = pair.querySelectorAll("textarea");
        return { spoken: spoken.value, written: written.value };
      });
      change((item) => (item.examples = pairs.filter((pair) => pair.spoken.trim() && pair.written.trim()))).catch(() => {});
    }, 700);
    const pair = (example) => {
      const element = h(
        "div",
        { class: "example" },
        h("textarea", { rows: 2, value: example.spoken, placeholder: "What you say", "aria-label": "What you say", onInput: update }),
        h("textarea", { rows: 2, value: example.written, placeholder: "What should come out", "aria-label": "What should come out", onInput: update }),
        iconButton("close", "Remove example", () => {
          element.remove();
          update();
        }),
      );
      return element;
    };
    box.append(...current.examples.map(pair));
    return h(
      "div",
      { class: "field" },
      h("span", {}, "Examples"),
      h("small", {}, "Two or three good examples teach a small model more than long instructions."),
      box,
      h(
        "button",
        { type: "button", class: "link", onClick: () => box.append(pair({ spoken: "", written: "" })) },
        "Add an example",
      ),
    );
  }

  function trial(current) {
    const input = h("textarea", {
      rows: 2,
      value: SAMPLES[current.id] ?? "kal ki meeting 3 baje hai please sab ko bata dena",
      "aria-label": "Text to try",
      spellcheck: false,
    });
    const output = h("div", { class: "trial-output" });
    const run = h(
      "button",
      {
        type: "button",
        class: "button",
        onClick: async () => {
          run.disabled = true;
          fill(output, h("p", { class: "quiet" }, "Working…"));
          const context = current.context === "none" ? null : "Assalam o alaikum, main kal subah das baje tak office pohanch jaunga, phir hum report dekh lein ge.";
          try {
            const result = await call("try_mode", { mode: mode(), text: input.value, context });
            fill(
              output,
              h("p", { class: "spoken", dir: "auto" }, result.text),
              h("p", { class: result.notice ? "notice" : "quiet" }, result.notice ?? `${(result.rewrite_ms / 1000).toFixed(1)} s`),
            );
          } catch (problem) {
            fill(output);
            toast(String(problem), "problem");
          }
          run.disabled = false;
        },
      },
      "Try it",
    );
    return h("div", { class: "field trial" }, h("span", {}, "Try it"), input, run, output);
  }

  drawList();
  drawEditor();
  return watch("config", drawList);
}
