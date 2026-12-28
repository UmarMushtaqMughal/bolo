// Who spoke when in a recording: a lane for each voice, with the loudness of the
// recording in it if there still is one.

import { clock, fill, h, iconButton, length } from "./dom.js";
import { BAR, bar, colour, fit, PITCH } from "./wave.js";

/** The user in a transcript, as in notes.rs. */
export const ME = "Me";
const VOICES = 6;

/** The voices of a transcript with how long each one speaks. The user comes first,
    the others in the order in which they begin. */
export function voicesOf(segments) {
  const voices = new Map();
  for (const { speaker, start_ms: from, end_ms: to } of segments) {
    const voice = voices.get(speaker) ?? { name: speaker, ms: 0, turns: 0 };
    voice.ms += Math.max(0, to - from);
    voices.set(speaker, voice);
  }
  const sorted = [...voices.values()].sort((a, b) => (b.name === ME) - (a.name === ME));
  const total = sorted.reduce((sum, voice) => sum + voice.ms, 0) || 1;
  const others = sorted.some((voice) => voice.name === ME) ? 0 : 1;
  return sorted.map((voice, index) => {
    // Teal belongs to the user, also where the user does not speak.
    const number = index + others;
    return { ...voice, share: voice.ms / total, tone: `--voice-${number < VOICES ? number : 1 + ((number - 1) % (VOICES - 1))}` };
  });
}

/** "Me" is how the transcript is stored, not how it is read. */
export const spokenName = (name) => (name === ME ? "You" : name === "Them" ? "The others" : name || "Speaker");

/** Distances for the ruler, in seconds. */
const STEPS = [5, 10, 15, 30, 60, 120, 300, 600, 900, 1800, 3600];

function ruler(duration) {
  const step = STEPS.find((candidate) => duration / 1000 / candidate <= 7) ?? STEPS.at(-1);
  const marks = [];
  for (let at = 0; at * 1000 <= duration; at += step) {
    // The last one needs room for its text.
    if (at * 1000 <= duration * 0.96) {
      marks.push(h("span", { vars: { "--at": (at * 1000) / duration } }, clock(at * 1000)));
    }
  }
  return h("div", { class: "ruler" }, marks);
}

/** `loudness` has values from 0 to 255 for the microphone and for the computer's
    sound, or is `null` if the recording is gone. `onSeek` gets milliseconds,
    `onVoice` the voice whose name was pressed and the button. */
export function createTimeline({ segments, voices, duration, loudness, marks = [], onSeek, onVoice }) {
  const tip = h("div", { class: "timeline-tip", hidden: true });
  const head = h("div", { class: "playhead", hidden: true });
  const field = h("div", {
    class: "timeline-field",
    role: "slider",
    tabIndex: 0,
    "aria-label": "Place in the recording",
    "aria-valuemin": 0,
    "aria-valuemax": Math.round(duration / 1000),
    "aria-valuenow": 0,
    "aria-valuetext": clock(0),
  });
  let position = 0;

  const lanes = voices.map((voice) => ({ voice, canvas: h("canvas", { "aria-hidden": "true" }) }));
  fill(
    field,
    lanes.map(({ canvas }) => canvas),
    marks.map((at) => h("span", { class: "mark-flag", title: `Marked at ${clock(at)}`, vars: { "--at": at / duration } })),
    head,
    tip,
  );
  const element = h(
    "div",
    { class: "timeline" },
    h(
      "div",
      { class: "lane-names" },
      voices.map((voice) =>
        h(
          "button",
          { type: "button", vars: { "--voice": `var(${voice.tone})` }, title: "Rename or show alone", onClick: (event) => onVoice(voice, event.currentTarget) },
          h("strong", { dir: "auto" }, spokenName(voice.name)),
          h("span", {}, `${Math.round(voice.share * 100)}%`),
          h("small", {}, length(voice.ms)),
        ),
      ),
    ),
    field,
    h("span", {}),
    ruler(duration),
  );

  /** How loud a voice is in a piece of time, from 0 to 1. */
  function levels(voice, count) {
    const spoken = new Float32Array(count);
    const each = duration / count;
    for (const segment of segments) {
      if (segment.speaker !== voice.name) {
        continue;
      }
      const last = Math.min(count - 1, Math.floor(segment.end_ms / each));
      for (let index = Math.floor(segment.start_ms / each); index <= last; index += 1) {
        const from = Math.max(segment.start_ms, index * each);
        const to = Math.min(segment.end_ms, (index + 1) * each);
        spoken[index] += Math.max(0, to - from) / each;
      }
    }
    const track = voice.name === ME ? loudness?.microphone : loudness?.system;
    if (track?.length) {
      const loudest = Math.max(24, ...track);
      for (let index = 0; index < count; index += 1) {
        const from = Math.floor((index / count) * track.length);
        const to = Math.max(from + 1, Math.floor(((index + 1) / count) * track.length));
        spoken[index] *= 0.25 + (0.75 * Math.max(...track.slice(from, to))) / loudest;
      }
    }
    return spoken;
  }

  function draw() {
    for (const { voice, canvas } of lanes) {
      const { context, ratio, width, height } = fit(canvas);
      const count = Math.floor(width / (PITCH * ratio));
      if (count < 1) {
        continue;
      }
      const loud = colour(canvas, voice.tone);
      const quiet = colour(canvas, "--line-strong");
      const room = height / ratio;
      levels(voice, count).forEach((level, index) => {
        const speaks = level > 0.08;
        context.fillStyle = speaks ? loud : quiet;
        bar(context, index * PITCH * ratio, speaks ? 4 + (room - 4) * Math.min(1, level) : BAR, height, ratio);
      });
    }
  }

  const moment = (event) => {
    const box = field.getBoundingClientRect();
    return Math.min(1, Math.max(0, (event.clientX - box.left) / box.width)) * duration;
  };

  field.addEventListener("pointermove", (event) => {
    const at = moment(event);
    const said = segments.filter((segment) => segment.start_ms <= at && segment.end_ms >= at);
    fill(
      tip,
      h("time", {}, clock(at)),
      said.map((segment) => h("p", { dir: "auto" }, h("strong", {}, `${spokenName(segment.speaker)}: `), segment.text)),
    );
    tip.hidden = false;
    tip.style.setProperty("--at", at / duration);
    // It never reaches over the edges.
    const box = field.getBoundingClientRect();
    const wide = tip.offsetWidth;
    const middle = (at / duration) * box.width;
    tip.style.setProperty("--shift", `${Math.max(-middle, Math.min(box.width - middle - wide, -wide / 2))}px`);
  });
  field.addEventListener("pointerleave", () => {
    tip.hidden = true;
  });
  field.addEventListener("click", (event) => onSeek(moment(event)));
  field.addEventListener("keydown", (event) => {
    const step = { ArrowLeft: -5000, ArrowRight: 5000 }[event.key];
    if (step) {
      event.preventDefault();
      onSeek(Math.min(duration, Math.max(0, position + step)));
    }
  });

  const resized = new ResizeObserver(draw);
  resized.observe(field);
  const light = matchMedia("(prefers-color-scheme: dark)");
  light.addEventListener("change", draw);

  return {
    element,
    draw,
    /** Where the playback is, in milliseconds. */
    place(at) {
      position = at;
      head.hidden = false;
      head.style.setProperty("--at", Math.min(1, at / duration));
      field.setAttribute("aria-valuenow", Math.round(at / 1000));
      field.setAttribute("aria-valuetext", clock(at));
    },
    stop() {
      resized.disconnect();
      light.removeEventListener("change", draw);
    },
  };
}

const SPEEDS = [1, 1.25, 1.5, 2];

/** Plays a recording. `onTime` hears where it is, many times a second. */
export function createPlayer(address, duration, onTime) {
  const audio = new Audio();
  audio.preload = "metadata";
  audio.src = address;
  const time = h("time", {}, clock(0));
  let frame = 0;
  let speed = 0;

  const play = iconButton("play", "Play", () => (audio.paused ? audio.play().catch(() => {}) : audio.pause()));
  const rate = h(
    "button",
    {
      type: "button",
      class: "rate",
      title: "Speed",
      onClick: () => {
        speed = (speed + 1) % SPEEDS.length;
        audio.playbackRate = SPEEDS[speed];
        rate.textContent = `${SPEEDS[speed]}×`;
      },
    },
    "1×",
  );
  const element = h("div", { class: "player" }, play, time, h("span", { class: "facts" }, `of ${clock(duration)}`), rate);

  function tell() {
    const at = audio.currentTime * 1000;
    time.textContent = clock(at);
    onTime(at, !audio.paused);
  }
  function tick() {
    tell();
    frame = audio.paused ? 0 : requestAnimationFrame(tick);
  }
  function changed() {
    const next = iconButton(audio.paused ? "play" : "pause", audio.paused ? "Play" : "Pause", () => {});
    play.replaceChildren(...next.childNodes);
    play.title = next.title;
    play.setAttribute("aria-label", next.title);
    cancelAnimationFrame(frame);
    tick();
  }
  audio.addEventListener("play", changed);
  audio.addEventListener("pause", changed);
  audio.addEventListener("seeked", tell);
  audio.addEventListener("error", () => {
    play.disabled = true;
    play.title = "The recording cannot be played.";
  });

  return {
    element,
    seek(ms) {
      audio.currentTime = ms / 1000;
      tell();
    },
    toggle: () => play.click(),
    stop() {
      cancelAnimationFrame(frame);
      audio.pause();
      audio.removeAttribute("src");
      audio.load();
    },
  };
}
