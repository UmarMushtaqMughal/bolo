// A button that shows a shortcut. Click it, then press the new key.

import { call } from "./bridge.js";
import { h, keys, toast } from "./dom.js";
import { saveConfig, state } from "./store.js";

const KEY_NAMES = {
  Semicolon: ";",
  Equal: "=",
  Comma: ",",
  Minus: "-",
  Period: ".",
  Slash: "/",
  Backquote: "`",
  BracketLeft: "[",
  Backslash: "\\",
  BracketRight: "]",
  Quote: "'",
};

/** `name` is a field of `config.hotkeys`. */
export function shortcutButton(name) {
  const isRequired = name === "dictate";
  const button = h("button", {
    type: "button",
    class: "shortcut",
    title: "Click, then press the key you want",
    onClick: listen,
  });
  // A key that is only used alone when it is released without another one.
  let alone = null;

  function draw() {
    button.classList.remove("recording");
    button.replaceChildren(keys(state.config.hotkeys[name]));
  }

  function listen() {
    if (button.classList.contains("recording")) {
      return;
    }
    // Bolo's own shortcuts must not react to the keys being tried.
    call("pause_shortcuts", { paused: true });
    button.classList.add("recording");
    button.textContent = isRequired ? "Press a key, Esc to keep" : "Press the keys, Backspace for none";
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("keyup", onRelease, true);
    window.addEventListener("blur", giveUp);
  }

  async function finish(text) {
    window.removeEventListener("keydown", onKey, true);
    window.removeEventListener("keyup", onRelease, true);
    window.removeEventListener("blur", giveUp);
    alone = null;
    if (text !== null) {
      try {
        const normal = text && (await call("check_shortcut", { text }));
        await saveConfig((config) => (config.hotkeys[name] = normal));
      } catch (problem) {
        toast(String(problem), "problem");
      }
    }
    await call("pause_shortcuts", { paused: false });
    draw();
  }

  const giveUp = () => finish(null);

  function onKey(event) {
    event.preventDefault();
    event.stopPropagation();
    if (event.repeat) {
      return;
    }
    const modified = event.ctrlKey || event.altKey || event.metaKey;
    if (event.code === "Escape" && !modified) {
      finish(null);
      return;
    }
    if (event.code === "Backspace" && !modified && !isRequired) {
      finish("");
      return;
    }
    const modifier = event.code.match(/^(Control|Alt|Shift|Meta)(Left|Right)$/);
    if (modifier) {
      alone = `${modifier[2]}${modifier[1] === "Control" ? "Ctrl" : modifier[1]}`;
      return;
    }
    if (event.code === "CapsLock" && !modified && !event.shiftKey) {
      alone = "CapsLock";
      return;
    }
    alone = null;
    const key = KEY_NAMES[event.code] ?? event.code.replace(/^(Key|Digit|Arrow)/, "");
    const parts = [event.ctrlKey && "Ctrl", event.altKey && "Alt", event.shiftKey && "Shift", event.metaKey && "Win", key];
    finish(parts.filter(Boolean).join("+"));
  }

  function onRelease(event) {
    event.preventDefault();
    if (!alone) {
      return;
    }
    if (alone === "CapsLock" && event.getModifierState("CapsLock")) {
      toast("Caps Lock is on now. Shift + Caps Lock turns it off.");
    }
    finish(alone);
  }

  draw();
  return button;
}
