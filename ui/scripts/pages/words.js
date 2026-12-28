import { button, debounce, fill, h, icon, iconButton, row, toggle } from "../dom.js";
import { saveConfig, state } from "../store.js";

export function render(container, { head }) {
  const terms = h("div", { class: "terms" });
  const rules = h("div", { class: "rules" });
  const entry = h("input", {
    type: "text",
    placeholder: "Add a name or term, then press Enter",
    "aria-label": "Add a name or term",
    onKeydown: (event) => {
      if (event.key !== "Enter" || !entry.value.trim()) {
        return;
      }
      const added = entry.value.split(",").map((term) => term.trim()).filter(Boolean);
      entry.value = "";
      saveConfig((config) => {
        const known = new Set(config.vocabulary.terms);
        config.vocabulary.terms.push(...added.filter((term) => !known.has(term)));
      }).then(drawTerms).catch(() => {});
    },
  });

  head({ title: "Vocabulary" });
  container.append(
    h(
      "section",
      { class: "part" },
      h("h2", {}, "Names and terms"),
      h("p", { class: "quiet" }, "People, products and jargon. The language model spells them your way."),
      entry,
      terms,
      row(
        "Also hint the speech model",
        "Can help with names it keeps mishearing. Turn it off again if it starts hearing them everywhere.",
        toggle("Also hint the speech model", state.config.speech.hint_vocabulary, (value) =>
          saveConfig((config) => (config.speech.hint_vocabulary = value)).catch(() => {}),
        ),
      ),
    ),
    h(
      "section",
      { class: "part" },
      h("h2", {}, "Replacements"),
      h("p", { class: "quiet" }, "Always applied, in every mode, to whole words. Write \\n for a new line."),
      rules,
      button(
        "Add a replacement",
        () => {
          const added = rule({ from: "", to: "", match_case: false });
          rules.append(added);
          added.querySelector("input").focus();
        },
        { symbol: "plus" },
      ),
    ),
  );

  function drawTerms() {
    fill(
      terms,
      state.config.vocabulary.terms.map((term) =>
        h(
          "span",
          { class: "term", dir: "auto" },
          term,
          h(
            "button",
            {
              type: "button",
              "aria-label": `Remove ${term}`,
              onClick: () =>
                saveConfig((config) => {
                  config.vocabulary.terms = config.vocabulary.terms.filter((other) => other !== term);
                }).then(drawTerms).catch(() => {}),
            },
            icon("close", 12),
          ),
        ),
      ),
    );
  }

  const store = debounce(() => {
    const replacements = [...rules.children]
      .map((element) => ({
        from: element.querySelector(".from").value,
        to: element.querySelector(".to").value,
        match_case: element.querySelector(".case").checked,
      }))
      .filter((item) => item.from.trim());
    saveConfig((config) => (config.vocabulary.replacements = replacements)).catch(() => {});
  });

  function rule(replacement) {
    const element = h(
      "div",
      { class: "rule" },
      h("input", { class: "from", type: "text", value: replacement.from, placeholder: "When you say", "aria-label": "When you say", dir: "auto", onInput: store }),
      h("span", { "aria-hidden": "true" }, "→"),
      h("input", { class: "to", type: "text", value: replacement.to, placeholder: "Write", "aria-label": "Write", dir: "auto", onInput: store }),
      h("label", { class: "match" }, h("input", { class: "case", type: "checkbox", checked: replacement.match_case, onChange: store }), "Match case"),
      iconButton("close", "Remove replacement", () => {
        element.remove();
        store();
      }),
    );
    return element;
  }

  drawTerms();
  fill(rules, state.config.vocabulary.replacements.map(rule));
}
