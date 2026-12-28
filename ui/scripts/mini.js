// The mini: a small oval of dark glass with a few bars that go up and down with
// the voice. Their colour says the rest: green while you speak, blue while the
// words are being written, red when something went wrong.
//
// This is the picture in the settings, and the mini itself on macOS and Linux. On
// Windows Bolo draws it without a page: mini/ in crates/bolo-app is the same.

const BARS = 7;
/** So many are left beside a message; also in designs.css. */
const BARS_BESIDE_WORDS = 5;
/** Heights in pixels: a dot, and as loud as it gets. */
const REST = 3;
const FULL = 17;
/** Milliseconds between two pictures; also in orb.js. */
const PAUSE = 30;

export function createMini(element) {
  const bars = Array.from({ length: BARS }, () => document.createElement("i"));
  element.querySelector(".bars").replaceChildren(...bars);
  const words = element.querySelector(".words");
  const calm = matchMedia("(prefers-reduced-motion: reduce)");

  let frame = 0;
  let last = 0;
  let time = 0;
  let state = "idle";
  let level = 0;
  let goal = 0;
  let work = 0;
  let alarm = 0;

  /** From 0 to 1, for one of the bars. */
  function height(index) {
    const count = words.textContent ? BARS_BESIDE_WORDS : BARS;
    const middle = (count - 1) / 2;
    const place = (index - middle) / (middle + 1);
    // Every bar has a rhythm of its own, and the ones in the middle go highest.
    const rhythm = 0.66 + 0.34 * Math.sin(time * (8 + ((index * 5) % 7)) + index * 2.4);
    const voice = level ** 0.8 * rhythm * (1 - 0.6 * place * place);
    // At work, one calm wave after the other goes from left to right.
    const wave = calm.matches ? 0.3 : 0.55 * Math.max(0, Math.sin(time * 6 - index * 0.7)) ** 2;
    // A problem stands still.
    const still = 0.85 * Math.max(0, 1 - Math.abs(place) * 1.15);
    return Math.max(voice, wave * work, still * alarm);
  }

  function draw(moment) {
    frame = requestAnimationFrame(draw);
    if (moment - last < PAUSE) {
      return;
    }
    const step = Math.min(0.05, (moment - last) / 1000);
    last = moment;
    time += step;
    // Up at once and gently down, as an ear hears it.
    level += (goal - level) * (1 - Math.exp(-step * (goal > level ? 30 : 9)));
    work += ((state === "working" ? 1 : 0) - work) * (1 - Math.exp(-step * 10));
    alarm += ((state === "problem" ? 1 : 0) - alarm) * (1 - Math.exp(-step * 12));
    bars.forEach((bar, index) => {
      bar.style.height = `${(REST + (FULL - REST) * height(index)).toFixed(1)}px`;
    });
  }

  return {
    /** Draws only between start and stop, so a hidden oval costs nothing. */
    start() {
      if (!frame) {
        last = 0;
        frame = requestAnimationFrame(draw);
      }
    },
    /** What was drawn last stays. */
    stop() {
      cancelAnimationFrame(frame);
      frame = 0;
      level = 0;
      work = 0;
      alarm = 0;
    },
    /** listening, working, done, problem or idle */
    setState(next) {
      state = next;
      // When the text is in place, it leaves in the colour it had.
      if (next !== "done") {
        element.dataset.state = next;
      }
      if (next !== "listening") {
        goal = 0;
      }
    },
    setLevel(next) {
      goal = next;
    },
    /** A message beside the bars. */
    say(text) {
      words.textContent = text;
      element.classList.toggle("told", Boolean(text));
    },
  };
}
