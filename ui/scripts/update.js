// Asks whether to install a new version and shows what is new in it.

import { call, on } from "./bridge.js";
import { fill, h, iconButton } from "./dom.js";
import { dress } from "./glass.js";
import { markdown } from "./markdown.js";
import { createMark } from "./mark.js";

const offer = document.getElementById("offer");
const { config, version, update } = await call("snapshot");
const foot = h("div", { class: "offer-foot", "aria-live": "polite" });
let status = update;
let problem = "";

const later = () => call("answer_update", { answer: "later" });

async function install() {
  problem = "";
  try {
    // Bolo closes on the way, so an answer means that something went wrong.
    await call("answer_update", { answer: "install" });
  } catch (reason) {
    problem = String(reason);
  }
  drawFoot();
}

function drawFoot() {
  const installing = status.state === "installing";
  fill(
    foot,
    installing && h("progress", { "aria-label": "Installing" }),
    problem &&
      h(
        "p",
        { class: "problem" },
        `${problem} `,
        h("button", { type: "button", class: "link", onClick: () => call("open_release") }, "Open the download page"),
      ),
    installing
      ? h("p", { class: "quiet" }, "Installing. Bolo closes and comes back by itself.")
      : h(
          "div",
          { class: "offer-buttons" },
          h(
            "button",
            { type: "button", class: "link", onClick: () => call("answer_update", { answer: "skip" }) },
            "Skip this version",
          ),
          h("button", { type: "button", class: "button", onClick: later }, "Later"),
          h("button", { type: "button", class: "button primary", onClick: install }, "Install now"),
        ),
  );
}

function draw() {
  const { release } = status;
  fill(
    offer,
    h(
      "div",
      { class: "offer-head", "data-tauri-drag-region": true },
      createMark(26).element,
      h("span", {}, "Bolo"),
      iconButton("close", "Later", later),
    ),
    h(
      "div",
      { class: "offer-text" },
      h("h1", {}, `Bolo ${release.version} is ready`),
      h("p", {}, `You have ${version}. Installing takes a few seconds and keeps your settings, history and models.`),
    ),
    h("section", { class: "sheet", tabIndex: 0, "aria-label": "What is new" }, markdown(release.notes || "No description.")),
    foot,
  );
  drawFoot();
}

on("update", (next) => {
  const isOther = next.release?.version !== status.release?.version;
  status = next;
  if (!next.release) {
    return;
  }
  if (isOther) {
    draw();
  } else {
    drawFoot();
  }
});
window.addEventListener("keydown", (event) => {
  if (event.key === "Escape" && status.state !== "installing") {
    later();
  }
});

await dress(config.interface);
draw();
// A hidden page gets no animation frames, so a moment has to do.
setTimeout(() => call("reveal_update"), 90);
