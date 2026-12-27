// The mark doubles as the microphone button and the level meter.

const NAMESPACE = "http://www.w3.org/2000/svg";

const PARTS = [
  ["path", { class: "arc arc-3", d: "M20 33 A 30 30 0 0 1 80 33", "stroke-width": 5 }],
  ["path", { class: "arc arc-2", d: "M30 40 A 20 20 0 0 1 70 40", "stroke-width": 5.4 }],
  ["path", { class: "arc arc-1", d: "M40 46 A 10 10 0 0 1 60 46", "stroke-width": 5.8 }],
  ["path", { class: "bowl", d: "M14 47 C 16 68, 32 74, 50 74 S 84 68, 86 47", "stroke-width": 9 }],
  ["circle", { class: "dot", cx: 50, cy: 91, r: 6.6 }],
];

export function createMark(size) {
  const svg = document.createElementNS(NAMESPACE, "svg");
  svg.setAttribute("viewBox", "0 0 100 100");
  svg.setAttribute("width", size);
  svg.setAttribute("height", size);
  svg.setAttribute("aria-hidden", "true");
  svg.classList.add("mark");
  svg.dataset.state = "idle";
  for (const [name, attributes] of PARTS) {
    const part = document.createElementNS(NAMESPACE, name);
    for (const [key, value] of Object.entries(attributes)) {
      part.setAttribute(key, value);
    }
    svg.append(part);
  }

  let shown = 0;
  return {
    element: svg,
    /** idle, listening, working or problem */
    setState(state) {
      svg.dataset.state = state;
      if (state !== "listening") {
        shown = 0;
        svg.style.setProperty("--level", 0);
      }
    },
    /** Loudness from 0 to 1. Rises at once and falls gently, as an ear hears it. */
    setLevel(level) {
      shown = level > shown ? level : shown * 0.72 + level * 0.28;
      svg.style.setProperty("--level", shown.toFixed(3));
    },
  };
}
