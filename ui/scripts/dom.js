// Small helpers for building the interface. Text always goes in as text, never
// as markup, so nothing that was dictated can turn into HTML.

const present = (child) => child !== null && child !== undefined && child !== false && child !== "";

/** Replace what is inside `element`. Conditions that did not hold are left out. */
export function fill(element, ...children) {
  element.replaceChildren(...children.flat(3).filter(present));
}

export function h(tag, properties, ...children) {
  const element = document.createElement(tag);
  for (const [name, value] of Object.entries(properties ?? {})) {
    if (value === undefined || value === null || value === false) {
      continue;
    }
    if (name.startsWith("on")) {
      element.addEventListener(name.slice(2).toLowerCase(), value);
    } else if (name === "class") {
      element.className = value;
    } else if (name === "dataset") {
      Object.assign(element.dataset, value);
    } else if (name === "vars") {
      // CSS variables, which a style attribute may not set here.
      for (const [variable, content] of Object.entries(value)) {
        element.style.setProperty(variable, content);
      }
    } else if (name in element && !["list", "form", "role"].includes(name)) {
      element[name] = value;
    } else {
      element.setAttribute(name, value === true ? "" : value);
    }
  }
  element.append(...children.flat(3).filter(present));
  return element;
}

const ICONS = {
  speak: "M12 3a3 3 0 0 0-3 3v5a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3Z M5.5 11a6.5 6.5 0 0 0 13 0 M12 17.5V21",
  history: "M4 12a8 8 0 1 0 2.6-5.9 M4 4v3.6h3.6 M12 8v4.4l3 1.8",
  files: "M6 3.5h7.5L18.5 8.5V20a.6.6 0 0 1-.6.6H6.6A.6.6 0 0 1 6 20Z M13 3.7V9h5.2 M9.3 16.8v-2.4 M12.2 17.6v-4 M15.1 16.8v-2.4",
  meetings: "M8.6 11.2a3 3 0 1 0 0-6 3 3 0 0 0 0 6Z M2.8 19c.4-3.3 2.8-5 5.8-5s5.4 1.7 5.8 5 M16 5.4a2.8 2.8 0 0 1 0 5.4 M17.3 14.2c2.2.5 3.6 2.1 3.9 4.8",
  modes: "M4 7h9 M17 7h3 M15 5v4 M4 17h3 M11 17h9 M9 15v4",
  words: "M5 4.5h11a2.5 2.5 0 0 1 2.5 2.5v12.5H7.3A2.3 2.3 0 0 1 5 17.2Z M5 17.2c0-1.3 1-2.2 2.3-2.2h11.2 M8.6 8.4h6",
  settings: "M12 3.4 19.5 7.7v8.6L12 20.6 4.5 16.3V7.7Z M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6Z",
  copy: "M9 9h10.5v10.5H9Z M5.8 15H4.5V4.5H15v1.3",
  trash: "M4.5 7h15 M9.5 7V4.5h5V7 M6.8 7l.8 12.5h8.8l.8-12.5 M10.3 10.5v5.5 M13.7 10.5v5.5",
  check: "m5 12.6 4.4 4.4L19 7.4",
  close: "M6.5 6.5l11 11 M17.5 6.5l-11 11",
  search: "M10.8 17a6.2 6.2 0 1 0 0-12.4 6.2 6.2 0 0 0 0 12.4Z M15.4 15.4 20 20",
  save: "M12 4v11 M7.5 11 12 15.5 16.5 11 M5 19.5h14",
  plus: "M12 5.5v13 M5.5 12h13",
  back: "M14.5 6 8.5 12l6 6",
  down: "m7 10 5 5 5-5",
  open: "m10 7 5 5-5 5",
  retry: "M19.5 12a7.5 7.5 0 1 1-2.4-5.5 M19.5 4.5v3.6h-3.6",
  minimize: "M6 12.5h12",
  maximize: "M6.5 6.5h11v11h-11Z",
  more: "M6 12h.01 M12 12h.01 M18 12h.01",
  edit: "M5 19h3.2L18.6 8.6a2.26 2.26 0 0 0-3.2-3.2L5 15.8Z M13.6 7.2l3.2 3.2",
  flag: "M6 20.5V4.4 M6 5h11.5l-2.3 3.8 2.3 3.8H6",
  insert: "M9 4.5h6 M9 19.5h6 M12 4.5v15",
  play: "M8 5.2v13.6L19 12Z",
  pause: "M7.5 5.5h3v13h-3Z M13.5 5.5h3v13h-3Z",
  stop: "M7 7h10v10H7Z",
};
/** These are filled instead of drawn with a line. */
const SOLID = ["play", "pause", "stop"];

export function icon(name, size = 16) {
  const namespace = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(namespace, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("width", size);
  svg.setAttribute("height", size);
  svg.setAttribute("aria-hidden", "true");
  svg.classList.add("icon");
  svg.classList.toggle("solid", SOLID.includes(name));
  const path = document.createElementNS(namespace, "path");
  path.setAttribute("d", ICONS[name]);
  if (name === "more") {
    path.setAttribute("stroke-width", 2.6);
  }
  svg.append(path);
  return svg;
}

export function button(label, onClick, { symbol, kind = "", ...extra } = {}) {
  return h("button", { type: "button", class: `button ${kind}`, onClick, ...extra }, symbol && icon(symbol, 15), label);
}

export function iconButton(name, label, onClick, extra = {}) {
  return h("button", { class: "icon-button", type: "button", title: label, "aria-label": label, onClick, ...extra }, icon(name));
}

/** A choice between a few options. */
export function segmented(label, options, value, onChange) {
  const buttons = options.map(([key, text]) =>
    h(
      "button",
      {
        type: "button",
        role: "radio",
        tabIndex: key === value ? 0 : -1,
        "aria-checked": String(key === value),
        onKeydown: (event) => {
          const step = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -1, ArrowDown: 1 }[event.key];
          if (step) {
            event.preventDefault();
            const index = buttons.indexOf(event.currentTarget);
            const next = buttons[(index + step + buttons.length) % buttons.length];
            next.focus();
            next.click();
          }
        },
        onClick: () => {
          for (const [index, [other]] of options.entries()) {
            buttons[index].tabIndex = other === key ? 0 : -1;
            buttons[index].setAttribute("aria-checked", String(other === key));
          }
          onChange(key);
        },
      },
      text,
    ),
  );
  return h("div", { class: "segmented", role: "radiogroup", "aria-label": label }, buttons);
}

/** Views of the same thing. `options` are a key, a label and maybe a number. */
export function tabs(label, options, value, onChange) {
  const buttons = options.map(([key, text, count], index) =>
    h(
      "button",
      {
        type: "button",
        role: "tab",
        "aria-selected": String(key === value),
        tabIndex: key === value ? 0 : -1,
        onClick: () => choose(index),
        onKeydown: (event) => {
          const step = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
          if (step) {
            const next = (index + step + options.length) % options.length;
            choose(next);
            buttons[next].focus();
          }
        },
      },
      text,
      count > 0 && h("span", { class: "count" }, count),
    ),
  );
  function choose(index) {
    buttons.forEach((other, position) => {
      other.setAttribute("aria-selected", String(position === index));
      other.tabIndex = position === index ? 0 : -1;
    });
    onChange(options[index][0]);
  }
  return h("div", { class: "tabs", role: "tablist", "aria-label": label }, buttons);
}

/** A list of things to do or to choose, below `anchor`. An item is `null` for a
    line between two, or has a label and an action, and maybe a symbol, a detail,
    and whether it is chosen. */
export function openMenu(anchor, items, { label = "", end = false } = {}) {
  const isChoice = items.some((item) => item && "chosen" in item);
  const list = h(
    "div",
    { class: "menu", role: "menu", "aria-label": label, popover: "auto" },
    items.map((item) =>
      item
        ? h(
            "button",
            {
              type: "button",
              role: isChoice ? "menuitemradio" : "menuitem",
              "aria-checked": isChoice ? String(Boolean(item.chosen)) : undefined,
              class: item.danger ? "danger" : "",
              title: item.title,
              onClick: () => {
                list.hidePopover();
                item.action();
              },
            },
            isChoice ? (item.chosen ? icon("check", 15) : h("span", {})) : item.symbol ? icon(item.symbol, 15) : h("span", {}),
            h("span", { dir: "auto" }, item.label),
            item.hint && h("span", { class: "facts" }, item.hint),
            item.detail && h("small", {}, item.detail),
          )
        : h("hr", {}),
    ),
  );
  document.body.append(list);
  anchor.setAttribute("aria-expanded", "true");
  list.addEventListener("toggle", (event) => {
    if (event.newState === "closed") {
      anchor.setAttribute("aria-expanded", "false");
      list.remove();
    }
  });
  list.addEventListener("keydown", (event) => {
    if (["Escape", "Tab"].includes(event.key)) {
      list.hidePopover();
      anchor.focus();
      return;
    }
    const step = { ArrowDown: 1, ArrowUp: -1 }[event.key];
    if (step) {
      event.preventDefault();
      const buttons = [...list.querySelectorAll("button")];
      const at = buttons.indexOf(document.activeElement);
      buttons[(at + step + buttons.length) % buttons.length].focus();
    }
  });
  list.showPopover();
  const from = anchor.getBoundingClientRect();
  const size = list.getBoundingClientRect();
  const left = end ? from.right - size.width : from.left;
  list.style.left = `${Math.max(8, Math.min(left, innerWidth - size.width - 8))}px`;
  // Below what was pressed, if necessary with a scroll bar. Above it only where
  // there is hardly any room.
  const below = innerHeight - from.bottom - 12;
  const goesUp = size.height > below && below < 220 && from.top > below;
  list.style.maxHeight = `${goesUp ? from.top - 12 : below}px`;
  list.style.top = goesUp ? `${from.top - 4 - Math.min(size.height, from.top - 12)}px` : `${from.bottom + 4}px`;
  (list.querySelector('[aria-checked="true"]') ?? list.querySelector("button"))?.focus();
}

export function toggle(label, value, onChange, extra = {}) {
  return h(
    "label",
    { class: "switch" },
    h("input", {
      type: "checkbox",
      role: "switch",
      checked: value,
      "aria-label": label,
      onChange: (event) => onChange(event.target.checked),
      ...extra,
    }),
    h("span", { class: "track" }),
  );
}

export function select(label, options, value, onChange) {
  return h(
    "select",
    { "aria-label": label, onChange: (event) => onChange(event.target.value) },
    options.map(([key, text]) => h("option", { value: key, selected: String(key) === String(value) }, text)),
  );
}

/** A settings row: what it is, what it does, and its control. */
export function row(title, description, control, extra = "") {
  return h(
    "div",
    { class: `row ${extra}` },
    h("div", { class: "row-text" }, h("h3", {}, title), description && h("p", {}, description)),
    control && h("div", { class: "row-control" }, control),
  );
}

export function keys(shortcut) {
  const parts = shortcut ? shortcut.split("+").filter(Boolean) : ["not set"];
  return h(
    "span",
    { class: "keys", "aria-label": shortcut },
    // "RightCtrl" is one key with two words on it.
    parts.map((part) => h("kbd", {}, part.replace(/([a-z])([A-Z])/, "$1 $2"))),
  );
}

let toastTimer;

export function toast(message, kind = "note") {
  const area = document.getElementById("toasts");
  area.replaceChildren(h("p", { class: `toast ${kind}` }, message));
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => area.replaceChildren(), kind === "problem" ? 9000 : 2600);
}

function ask(content, answer) {
  const dialog = document.getElementById("dialog");
  return new Promise((resolve) => {
    const finish = (value) => {
      dialog.close();
      resolve(value);
    };
    dialog.replaceChildren(...content(finish));
    dialog.oncancel = () => resolve(answer);
    dialog.showModal();
  });
}

/** Ask before something that cannot be undone. */
export function confirmAction(question, action) {
  return ask(
    (finish) => [
      h("p", {}, question),
      h(
        "div",
        { class: "buttons" },
        button("Cancel", () => finish(false)),
        button(action, () => finish(true), { kind: "danger" }),
      ),
    ],
    false,
  );
}

/** Ask for a short text. The answer is empty if the user changed their mind. */
export function askForText(question, value, action) {
  return ask((finish) => {
    const field = h("input", { type: "text", value, maxLength: 80, autofocus: true });
    const form = h(
      "form",
      {
        onSubmit: (event) => {
          event.preventDefault();
          finish(field.value.trim());
        },
      },
      h("label", {}, h("span", {}, question), field),
      h(
        "div",
        { class: "buttons" },
        button("Cancel", () => finish("")),
        h("button", { type: "submit", class: "button primary" }, action),
      ),
    );
    setTimeout(() => field.select());
    return [form];
  }, "");
}

export function debounce(action, delay = 600) {
  let timer;
  return (...values) => {
    clearTimeout(timer);
    timer = setTimeout(() => action(...values), delay);
  };
}

/** A duration to read, no more precise than is useful. */
export function length(ms) {
  const seconds = Math.round(ms / 1000);
  if (seconds < 60) {
    return `${seconds}\u00a0s`;
  }
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) {
    return minutes < 10 && seconds % 60 ? `${minutes}\u00a0min ${seconds % 60}\u00a0s` : `${minutes}\u00a0min`;
  }
  return `${Math.floor(minutes / 60)}\u00a0h ${minutes % 60}\u00a0min`;
}

export function clock(ms) {
  const seconds = Math.max(0, Math.floor(ms / 1000));
  const pad = (value) => String(value).padStart(2, "0");
  return seconds >= 3600
    ? `${Math.floor(seconds / 3600)}:${pad(Math.floor(seconds / 60) % 60)}:${pad(seconds % 60)}`
    : `${Math.floor(seconds / 60)}:${pad(seconds % 60)}`;
}

export const time = (ms) => new Date(ms).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });

/** Today, yesterday, or a date. */
export function day(ms) {
  const date = new Date(ms);
  const midnight = (value) => new Date(value.getFullYear(), value.getMonth(), value.getDate()).getTime();
  const days = Math.round((midnight(new Date()) - midnight(date)) / 86_400_000);
  if (days < 2) {
    return ["Today", "Yesterday"][Math.max(0, days)];
  }
  const options = { weekday: "short", day: "numeric", month: "short" };
  if (date.getFullYear() !== new Date().getFullYear()) {
    options.year = "numeric";
  }
  return date.toLocaleDateString([], options);
}

export const when = (ms) => (day(ms) === "Today" ? time(ms) : `${day(ms)}, ${time(ms)}`);

export function megabytes(bytes) {
  return bytes >= 1e9 ? `${(bytes / 1e9).toFixed(1)}\u00a0GB` : `${Math.round(bytes / 1e6)}\u00a0MB`;
}

/** The name of a program without its ending, such as "Chrome". */
export const program = (name) => name.replace(/\.exe$/i, "").replace(/^./, (first) => first.toUpperCase());

/** A text with headings and lists as one line. */
export const glance = (text) =>
  text
    .split("\n")
    .map((line) => line.replace(/^\s*(#+|[-*]( \[[ xX]\])?|\d+\.|>)\s+/, "").replace(/\*\*|`/g, "").trim())
    .filter(Boolean)
    .join(" ");
