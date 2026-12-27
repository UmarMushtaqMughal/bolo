// First start: choose a model and download it. Nothing is fetched before the
// user says so.

import { call } from "../bridge.js";
import { fill, h, megabytes, toast } from "../dom.js";
import { state, watch } from "../store.js";

export function firstRun(container, onReady) {
  let forWork = false;
  let withRewriting = true;
  const choices = h("div", { class: "options" });
  const foot = h("div", { class: "setup-foot" });

  const model = (id) => state.models.find((candidate) => candidate.id === id);
  const speech = () => {
    const suggested = model(state.recommendation.speech_model);
    return forWork && !suggested.commercial_use ? model("hinglish-apex") : suggested;
  };
  const language = () => model(state.recommendation.language_model);

  container.append(
    h(
      "section",
      { class: "sheet setup" },
      h("h1", {}, "Get Bolo ready"),
      h(
        "p",
        { class: "lead" },
        "Bolo runs entirely on this computer. It needs to download its models once. After that it works without internet.",
      ),
      choices,
      foot,
    ),
  );

  function option(name, checked, title, text, onChange, type = "radio") {
    return h(
      "label",
      { class: "option" },
      h("input", { type, name, checked, onChange }),
      h("span", {}, h("strong", {}, title), h("span", {}, text)),
    );
  }

  function draw() {
    const update = (change) => () => {
      change();
      draw();
    };
    fill(
      choices,
      option(
        "use",
        !forWork,
        "Personal use",
        "Best Roman Urdu, trained on Pakistani speech mixed with English. Its licence covers personal and non-commercial use only.",
        update(() => (forWork = false)),
      ),
      option(
        "use",
        forWork,
        "Work",
        "Free for commercial use. Also writes Roman Urdu, but it was trained on Hindi and misses some Urdu words.",
        update(() => (forWork = true)),
      ),
      option(
        "rewriting",
        withRewriting,
        "Fix punctuation and slips",
        "Adds a small language model that cleans up what you say and can write emails, chat messages and commit notes.",
        update(() => (withRewriting = !withRewriting)),
        "checkbox",
      ),
    );
    drawFoot();
  }

  function drawFoot() {
    const running = state.install;
    if (running) {
      const share = running.received / Math.max(1, running.total);
      const left = (running.total - running.received) / Math.max(1, running.bytes_per_second);
      fill(
        foot,
        h("progress", { max: 1, value: share, "aria-label": running.name }),
        h(
          "p",
          {},
          `${running.name}, ${megabytes(running.received)} of ${megabytes(running.total)}`,
          running.bytes_per_second > 0 && `, about ${Math.max(1, Math.ceil(left / 60))} min left`,
        ),
        h("button", { type: "button", class: "button", onClick: () => call("cancel_install") }, "Pause"),
      );
      return;
    }
    const wanted = [speech(), withRewriting && language()].filter((item) => item && !item.installed);
    const size = wanted.reduce((total, item) => total + item.bytes, 50e6);
    fill(
      foot,
      h("button", { type: "button", class: "button primary", onClick: install }, `Download ${megabytes(size)}`),
      h("p", { class: "quiet" }, `From Hugging Face and GitHub to ${state.data_folder}`),
    );
  }

  async function install() {
    const ids = [speech().id, withRewriting && language().id].filter(Boolean);
    for (const id of ids) {
      if (model(id)?.installed) {
        continue;
      }
      const finished = new Promise((resolve) => {
        const stop = watch("models", () => {
          stop();
          resolve();
        });
      });
      try {
        await call("install_model", { id });
      } catch (problem) {
        toast(String(problem), "problem");
        return;
      }
      await finished;
      if (!model(id)?.installed) {
        drawFoot();
        return;
      }
    }
    onReady();
  }

  draw();
  const stop = watch("install", drawFoot);
  return stop;
}
