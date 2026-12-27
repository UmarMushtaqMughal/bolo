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
  models: "M12 3.4 20 7.7v8.6l-8 4.3-8-4.3V7.7Z M4.2 7.9 12 12l7.8-4.1 M12 12v8.4",
  settings: "M12 15.2a3.2 3.2 0 1 0 0-6.4 3.2 3.2 0 0 0 0 6.4Z M12 3v2.4 M12 18.6V21 M3 12h2.4 M18.6 12H21 M5.6 5.6l1.7 1.7 M16.7 16.7l1.7 1.7 M18.4 5.6l-1.7 1.7 M7.3 16.7l-1.7 1.7",
  copy: "M9 9h10.5v10.5H9Z M5.8 15H4.5V4.5H15v1.3",
  trash: "M4.5 7h15 M9.5 7V4.5h5V7 M6.8 7l.8 12.5h8.8l.8-12.5 M10.3 10.5v5.5 M13.7 10.5v5.5",
  check: "m5 12.6 4.4 4.4L19 7.4",
  close: "M6.5 6.5l11 11 M17.5 6.5l-11 11",
  search: "M10.8 17a6.2 6.2 0 1 0 0-12.4 6.2 6.2 0 0 0 0 12.4Z M15.4 15.4 20 20",
  download: "M12 4v11 M7.5 11 12 15.5 16.5 11 M5 19.5h14",
  folder: "M3.8 6.5a1 1 0 0 1 1-1h4.6l2 2.4h7.8a1 1 0 0 1 1 1v9a1 1 0 0 1-1 1H4.8a1 1 0 0 1-1-1Z",
  plus: "M12 5.5v13 M5.5 12h13",
  back: "M14.5 6 8.5 12l6 6",
  retry: "M19.5 12a7.5 7.5 0 1 1-2.4-5.5 M19.5 4.5v3.6h-3.6",
  minimize: "M6 12.5h12",
  maximize: "M6.5 6.5h11v11h-11Z",
};

export function icon(name, size = 18) {
  const namespace = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(namespace, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("width", size);
  svg.setAttribute("height", size);
  svg.setAttribute("aria-hidden", "true");
  svg.classList.add("icon");
  const path = document.createElementNS(namespace, "path");
  path.setAttribute("d", ICONS[name]);
  svg.append(path);
  return svg;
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
        "aria-checked": String(key === value),
        onClick: () => {
          for (const [index, [other]] of options.entries()) {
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

export function toggle(label, value, onChange) {
  return h(
    "label",
    { class: "switch" },
    h("input", {
      type: "checkbox",
      role: "switch",
      checked: value,
      "aria-label": label,
      onChange: (event) => onChange(event.target.checked),
    }),
    h("span", { class: "track" }),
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
  toastTimer = setTimeout(() => area.replaceChildren(), kind === "problem" ? 9000 : 3200);
}

/** Ask before something that cannot be undone. */
export function confirmAction(question, action) {
  const dialog = document.getElementById("dialog");
  return new Promise((resolve) => {
    const finish = (answer) => {
      dialog.close();
      resolve(answer);
    };
    dialog.replaceChildren(
      h("p", {}, question),
      h(
        "div",
        { class: "buttons" },
        h("button", { type: "button", class: "button", onClick: () => finish(false) }, "Keep"),
        h("button", { type: "button", class: "button danger", onClick: () => finish(true) }, action),
      ),
    );
    dialog.oncancel = () => resolve(false);
    dialog.showModal();
  });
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

export function when(ms) {
  const date = new Date(ms);
  const time = date.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  const day = (value) => new Date(value.getFullYear(), value.getMonth(), value.getDate()).getTime();
  const days = Math.round((day(new Date()) - day(date)) / 86_400_000);
  if (days === 0) {
    return time;
  }
  if (days === 1) {
    return `Yesterday, ${time}`;
  }
  const options = { day: "numeric", month: "short" };
  if (date.getFullYear() !== new Date().getFullYear()) {
    options.year = "numeric";
  }
  return `${date.toLocaleDateString([], options)}, ${time}`;
}

export function megabytes(bytes) {
  return bytes >= 1e9 ? `${(bytes / 1e9).toFixed(1)}\u00a0GB` : `${Math.round(bytes / 1e6)}\u00a0MB`;
}
