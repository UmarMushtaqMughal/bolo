import { call } from "../bridge.js";
import { confirmAction, fill, h, iconButton, megabytes, toast } from "../dom.js";
import { saveConfig, state, watch } from "../store.js";

const GROUPS = [
  ["speech", "Speech", "Turns your voice into words. One is used at a time."],
  ["language", "Language", "Fixes and rewrites the words. Optional."],
  ["speakers", "Speakers", "Tells people in a meeting apart. Optional."],
];

export function render(container) {
  const list = h("div", {});
  container.append(h("div", { class: "page-head" }, h("h1", {}, "Models")), list);

  function inUse(model) {
    if (model.role === "speech") {
      return state.speech.model === model.name || state.config.speech.model === model.id;
    }
    if (model.role === "language") {
      return state.config.llm.provider === "built_in" && (state.language.model === model.name || state.config.llm.model === model.id);
    }
    return state.config.meetings.detect_speakers;
  }

  async function use(model) {
    await saveConfig((config) => {
      if (model.role === "speech") {
        config.speech.model = model.id;
      } else if (model.role === "language") {
        config.llm.provider = "built_in";
        config.llm.model = model.id;
      } else {
        config.meetings.detect_speakers = true;
      }
    }).catch(() => {});
    draw();
  }

  async function remove(model) {
    if (await confirmAction(`Delete ${model.name}? You can download it again later (${megabytes(model.bytes)}).`, "Delete")) {
      try {
        await call("remove_model", { id: model.id });
      } catch (problem) {
        toast(String(problem), "problem");
      }
      state.models = await call("models");
      draw();
    }
  }

  function actions(model) {
    const install = state.install;
    if (install?.wanted === model.id) {
      return h(
        "div",
        { class: "model-action" },
        h("progress", { max: install.total, value: install.received, "aria-label": `Downloading ${model.name}` }),
        h("button", { type: "button", class: "button", onClick: () => call("cancel_install") }, "Pause"),
      );
    }
    if (!model.installed) {
      return h(
        "div",
        { class: "model-action" },
        h(
          "button",
          {
            type: "button",
            class: "button",
            disabled: Boolean(install),
            onClick: () => call("install_models", { ids: [model.id] }).catch((problem) => toast(String(problem), "problem")),
          },
          `Download ${megabytes(model.missing)}`,
        ),
      );
    }
    return h(
      "div",
      { class: "model-action" },
      inUse(model)
        ? h("span", { class: "in-use" }, "In use")
        : h("button", { type: "button", class: "button", onClick: () => use(model) }, "Use"),
      iconButton("trash", `Delete ${model.name}`, () => remove(model)),
    );
  }

  function draw() {
    fill(
      list,
      ...GROUPS.map(([role, title, text]) =>
        h(
          "section",
          { class: "sheet" },
          h("h2", {}, title),
          h("p", { class: "quiet" }, text),
          state.models
            .filter((model) => model.role === role)
            .map((model) =>
              h(
                "article",
                { class: "model" },
                h(
                  "div",
                  {},
                  h("h3", {}, model.name, model.recommended && h("em", {}, "suggested for this computer")),
                  h("p", {}, model.summary),
                  h(
                    "p",
                    { class: "model-facts" },
                    [model.languages, `${megabytes(model.bytes)} download`, `uses about ${megabytes(model.memory_mb * 1e6)} of memory`]
                      .filter(Boolean)
                      .join(", "),
                    h("br"),
                    `Licence: ${model.license}`,
                  ),
                ),
                actions(model),
              ),
            ),
        ),
      ),
      h(
        "p",
        { class: "quiet foot" },
        "Models come from Hugging Face and are checked against their published checksums. Bolo uses the internet only for them and to look for new versions of itself.",
      ),
    );
  }

  draw();
  const stops = ["models", "install", "status"].map((topic) => watch(topic, draw));
  return () => stops.forEach((stop) => stop());
}
