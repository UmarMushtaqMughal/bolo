// A voice as bars. This is the one picture Bolo uses everywhere: while you
// dictate, in the bar above other windows, and for each side of a meeting.

/** Width of a bar, and from one bar to the next, in CSS pixels. */
export const BAR = 2;
export const PITCH = 4;
/** So long one bar listens. At 60 pictures a second the strip then moves by one
    pixel each time, which looks smooth and stays sharp. */
const BAR_MS = 1000 / 15;
/** One sweep over the strip while the words are being written. */
const SWEEP_MS = 1400;

/** Give a canvas as many pixels as it takes on the screen. */
export function fit(canvas) {
  const ratio = window.devicePixelRatio || 1;
  const width = Math.round(canvas.clientWidth * ratio);
  const height = Math.round(canvas.clientHeight * ratio);
  if (canvas.width !== width || canvas.height !== height) {
    canvas.width = width;
    canvas.height = height;
  }
  const context = canvas.getContext("2d");
  context.clearRect(0, 0, width, height);
  return { context, ratio, width, height };
}

/** What a CSS variable means for this element in the current theme. */
export function colour(element, name) {
  const probe = document.createElement("span");
  probe.style.color = `var(${name})`;
  probe.hidden = true;
  element.parentElement.append(probe);
  const value = getComputedStyle(probe).color;
  probe.remove();
  return value;
}

/** A bar around the middle of the strip, with its edges on whole pixels. */
export function bar(context, x, height, room, ratio, width = BAR) {
  const wide = Math.max(1, Math.round(width * ratio));
  const tall = Math.max(wide, Math.round(height * ratio));
  context.beginPath();
  context.roundRect(Math.round(x), Math.round((room - tall) / 2), wide, tall, wide / 2);
  context.fill();
}

/** `tone` is the CSS variable with the colour of a live voice. */
export function createWave(canvas, { tone = "--live" } = {}) {
  const calm = matchMedia("(prefers-reduced-motion: reduce)");
  /** One value from 0 to 1 for each bar, the newest last. */
  let bars = [];
  let current = 0;
  let begun = 0;
  let state = "rest";
  let since = 0;
  let frame = 0;
  let colours = null;
  let coloured = 0;

  function look(moment) {
    // The theme can change at any time, but not many times a second.
    if (!colours || moment - coloured > 700) {
      coloured = moment;
      colours = { live: colour(canvas, tone), still: colour(canvas, "--ink-3"), quiet: colour(canvas, "--line-strong") };
    }
    return colours;
  }

  function draw(moment = performance.now()) {
    const { context, ratio, width, height } = fit(canvas);
    if (!width || !height) {
      return;
    }
    const { live, still, quiet } = look(moment);
    const pitch = PITCH * ratio;
    const room = height / ratio;
    const count = Math.ceil(width / pitch) + 1;
    const listens = state === "listen";
    const shift = listens ? Math.min(1, (moment - begun) / BAR_MS) * pitch : 0;
    const sweep = ((moment - since) % SWEEP_MS) / SWEEP_MS;
    for (let index = 0; index < count; index += 1) {
      const level = bars[bars.length - 1 - index] ?? 0;
      const x = width - (index + 1) * pitch - shift + pitch;
      const isVoice = level > 0.04;
      if (listens) {
        context.fillStyle = isVoice ? live : quiet;
      } else if (state === "work" && isVoice) {
        // What has been said is gone through from left to right.
        const place = x / width;
        const near = 1 - Math.min(1, Math.abs(place - sweep * 1.3 + 0.15) / 0.15);
        context.fillStyle = calm.matches || near <= 0 ? still : live;
      } else {
        context.fillStyle = quiet;
      }
      bar(context, x, isVoice ? 3 + (room - 3) * level ** 0.85 : BAR, height, ratio);
    }
  }

  function tick(moment) {
    frame = requestAnimationFrame(tick);
    if (state === "listen") {
      if (moment - begun > 1000) {
        // The page was hidden for a while.
        begun = moment;
      }
      while (moment - begun >= BAR_MS) {
        begun += BAR_MS;
        bars.push(current);
        current *= 0.35;
      }
      if (bars.length > 1200) {
        bars = bars.slice(-900);
      }
    }
    draw(moment);
  }

  function enter(next) {
    state = next;
    since = performance.now();
    cancelAnimationFrame(frame);
    frame = 0;
    if (next === "listen" || next === "work") {
      begun = since;
      frame = requestAnimationFrame(tick);
    } else {
      draw();
    }
  }

  const resized = new ResizeObserver(() => frame || draw());
  resized.observe(canvas);

  return {
    /** Loudness from 0 to 1. */
    push(level) {
      current = Math.max(current, level);
    },
    /** `past` are bars from before. */
    listen(past = []) {
      if (state !== "listen") {
        bars = [...past];
        current = 0;
        enter("listen");
      }
    },
    work() {
      if (state !== "work") {
        enter("work");
      }
    },
    /** A flat line. */
    rest() {
      bars = [];
      enter("rest");
    },
    stop() {
      cancelAnimationFrame(frame);
      frame = 0;
      resized.disconnect();
    },
  };
}

/** Who spoke when, as a small strip. `parts` has a number for each piece of time:
    0 for nobody, 1 for the first voice and so on. */
export function drawStrip(canvas, parts, tones) {
  const { context, ratio, width, height } = fit(canvas);
  if (!width || !parts.length) {
    return;
  }
  const colours = tones.map((name) => colour(canvas, name));
  const quiet = colour(canvas, "--line-strong");
  const count = Math.floor(width / (PITCH * ratio));
  for (let index = 0; index < count; index += 1) {
    const voice = parts[Math.floor((index / count) * parts.length)];
    context.fillStyle = voice ? colours[(voice - 1) % colours.length] : quiet;
    bar(context, index * PITCH * ratio, voice ? height / ratio : BAR, height, ratio);
  }
}
