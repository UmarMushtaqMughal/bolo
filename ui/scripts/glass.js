// Theme and glass of a window. The glass is the desktop's wallpaper as a few soft
// pixels, see glass.rs.

import { call } from "./bridge.js";

const wallpaper = document.getElementById("wallpaper");
const systemIsDark = matchMedia("(prefers-color-scheme: dark)");
let settings;
let drawnAt = 0;

/** Keep the wallpaper where it is on the screen while the window moves. */
export function place({ x, y, width, height }) {
  // It reaches a little over the edges, where blurring makes it fade.
  const extra = 48;
  wallpaper.style.width = `${width + 2 * extra}px`;
  wallpaper.style.height = `${height + 2 * extra}px`;
  wallpaper.style.transform = `translate(${-x - extra}px, ${-y - extra}px)`;
}

async function draw() {
  drawnAt = Date.now();
  const { theme, glass } = settings;
  if (!glass) {
    document.documentElement.dataset.glass = "off";
    wallpaper.style.backgroundImage = "none";
    return;
  }
  const dark = theme === "system" ? systemIsDark.matches : theme === "dark";
  const { native, picture, placement } = await call("backdrop", { dark });
  document.documentElement.dataset.glass = native ? "native" : "on";
  wallpaper.style.backgroundImage = picture ? `url("${picture}")` : "none";
  if (placement) {
    place(placement);
  }
}

/** Look as set in the interface part of the settings. */
export function dress(interfaceSettings) {
  settings = interfaceSettings;
  if (settings.theme === "system") {
    delete document.documentElement.dataset.theme;
  } else {
    document.documentElement.dataset.theme = settings.theme;
  }
  return draw();
}

systemIsDark.addEventListener("change", () => settings && draw());
// The wallpaper may have changed while the window was in the background.
window.addEventListener("focus", () => settings && Date.now() - drawnAt > 30_000 && draw());
