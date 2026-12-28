// The mark: the letter be, ب, as a bowl with its dot, and sound rising from it.

const NAMESPACE = "http://www.w3.org/2000/svg";

const LETTER = [
  ["path", { d: "M14 47 C 16 68, 32 74, 50 74 S 84 68, 86 47", "stroke-width": 9 }],
  ["circle", { class: "dot", cx: 50, cy: 91, r: 6.6 }],
];
const SOUND = [
  ["path", { d: "M30 40 A 20 20 0 0 1 70 40", "stroke-width": 5.4, opacity: 0.45 }],
  ["path", { d: "M40 46 A 10 10 0 0 1 60 46", "stroke-width": 5.8 }],
];
/** Below this size the sound would only be a smudge. */
const ROOM_FOR_SOUND = 32;

export function createMark(size) {
  const isSmall = size < ROOM_FOR_SOUND;
  const svg = document.createElementNS(NAMESPACE, "svg");
  svg.setAttribute("viewBox", isSmall ? "6 36 88 66" : "0 10 100 92");
  svg.setAttribute("width", size);
  svg.setAttribute("height", Math.round(size * (isSmall ? 0.75 : 0.92)));
  svg.setAttribute("aria-hidden", "true");
  svg.classList.add("mark");
  for (const [name, attributes] of isSmall ? LETTER : [...SOUND, ...LETTER]) {
    const part = document.createElementNS(NAMESPACE, name);
    for (const [key, value] of Object.entries(attributes)) {
      part.setAttribute(key, value);
    }
    if (isSmall && name === "path") {
      part.setAttribute("stroke-width", 12);
    } else if (isSmall) {
      part.setAttribute("r", 8.5);
    }
    svg.append(part);
  }
  return svg;
}
