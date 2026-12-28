import { call } from "../bridge.js";
import { button, clock, day, fill, h, icon, length, tabs, time, toast, when } from "../dom.js";
import { tasksOf } from "../notes.js";
import { state, watch } from "../store.js";
import { spokenName } from "../timeline.js";
import { createWave, drawStrip } from "../wave.js";
import { showTranscript, taskItem } from "./transcript.js";

const MOST = 200;
/** Quieter is not a voice. */
const VOICE = 0.14;
/** After so many seconds without a sound something may be wrong. */
const SILENT_S = 25;
/** The colours of drawStrip, as in timeline.js. */
const TONES = ["--voice-0", "--voice-1", "--voice-2", "--voice-3", "--voice-4", "--voice-5"];

/** What is done with a recording, and the steps of meeting.rs in it. */
const STAGES = [
  ["Voices", ["Telling speakers apart"]],
  ["Transcript", ["Loading the speech model", "Transcribing your side", "Transcribing the others"]],
  ["Notes", ["Writing notes"]],
];

/** Kept while the program runs. */
let view = "meetings";

export function render(container, { open, detail, head }) {
  if (detail) {
    const { id, from } = typeof detail === "object" ? detail : { id: detail, from: "meetings" };
    return showTranscript(container, id, { head, onBack: () => open(from) });
  }

  const live = h("section", { class: "live" });
  const work = h("section", { class: "meeting-work" });
  const waiting = h("div", {});
  const tabline = h("div", {});
  const list = h("div", { class: "meeting-list" });
  container.append(live, work, waiting, tabline, list);

  let stopLive = null;
  let meetings = [];
  let overviews = {};
  /** Draws the strips again, after a change of size or theme. */
  let redraw = () => {};

  async function attempt(command, parameters) {
    try {
      return await call(command, parameters);
    } catch (problem) {
      toast(String(problem), "problem");
      return null;
    }
  }

  function defaultTitle() {
    const now = Date.now();
    const date = new Date(now).toLocaleDateString([], { day: "numeric", month: "short" });
    return `Meeting, ${date} ${time(now)}`;
  }

  const startButton = () =>
    button([h("span", { class: "dot" }), "Start recording"], () => attempt("start_meeting", { title: defaultTitle() }), { kind: "primary" });

  function drawHead() {
    const isLive = Boolean(state.meeting.recording);
    head({
      title: "Meetings",
      actions: [button("Options", () => open("settings", "meetings")), !isLive && startButton()],
    });
  }

  /** The recording, as long as there is one. */
  function drawLive() {
    const isLive = Boolean(state.meeting.recording);
    live.hidden = !isLive;
    if (isLive === Boolean(stopLive)) {
      return;
    }
    stopLive?.();
    stopLive = isLive ? recordingView(live, attempt) : null;
    drawHead();
  }

  /** What happens to the meetings recorded before. */
  function drawWork() {
    const current = state.meeting.work;
    work.hidden = !["working", "failed"].includes(current.state);
    if (current.state === "failed") {
      fill(work, h("p", { class: "notice" }, current.message));
      return;
    }
    if (current.state !== "working") {
      return;
    }
    const { detect_speakers: tellsApart, summarize, capture_system_audio: hasOthers } = state.config.meetings;
    const stages = STAGES.filter(([name]) => (name !== "Voices" || (tellsApart && hasOthers)) && (name !== "Notes" || summarize));
    const at = stages.findIndex(([, steps]) => steps.includes(current.step));
    // The two sides are transcribed one after the other.
    const share = !hasOthers
      ? current.share
      : ({ "Transcribing your side": current.share / 2, "Transcribing the others": 0.5 + current.share / 2 }[current.step] ?? current.share);
    fill(
      work,
      h(
        "div",
        { class: "work-text" },
        h("strong", { dir: "auto" }, current.title || "Meeting"),
        h("span", { class: "quiet" }, `${current.step}. You can keep dictating.`),
      ),
      h(
        "div",
        { class: "stages" },
        stages.map(([name], index) =>
          h(
            "div",
            { class: index === at ? "current" : "" },
            h("progress", { max: 1, value: index < at ? 1 : index === at ? share : 0, "aria-label": name }),
            h("span", {}, name),
          ),
        ),
      ),
      button("Stop for now", () => call("cancel_meeting")),
    );
  }

  function drawWaiting(unfinished) {
    fill(
      waiting,
      unfinished.map((recording) =>
        h(
          "section",
          { class: "meeting-work" },
          h(
            "div",
            { class: "work-text" },
            h("strong", {}, "Not transcribed yet"),
            h("span", { class: "quiet" }, `A recording from ${when(recording.created_ms)}, ${length(recording.duration_ms)}.`),
          ),
          button("Transcribe it", () => attempt("resume_meeting", { folder: recording.folder })),
        ),
      ),
    );
  }

  const openTasks = () => meetings.flatMap((entry) => tasksOf(entry.notes).filter((task) => !task.done));

  function drawList() {
    fill(
      tabline,
      meetings.length > 0 &&
        tabs(
          "View",
          [
            ["meetings", "All meetings"],
            ["tasks", "Action items", openTasks().length],
          ],
          view,
          (next) => {
            view = next;
            drawContent();
          },
        ),
    );
    drawContent();
  }

  function drawContent() {
    if (meetings.length === 0) {
      fill(
        list,
        !state.meeting.recording &&
          h(
            "div",
            { class: "empty" },
            h("h2", {}, "Record a call without a bot"),
            h("p", {}, "Bolo records your microphone and what the computer plays, so it works with Zoom, Meet, Teams, WhatsApp and anything else you can hear."),
            h("p", {}, "Afterwards you see who spoke when, what was decided and who promised what. All of it stays on this computer."),
          ),
      );
    } else if (view === "tasks") {
      drawTasks();
    } else {
      drawMeetings();
    }
  }

  function drawMeetings() {
    const rows = meetings.map((entry) => {
      const { voices = [], strip = [] } = overviews[entry.id] ?? {};
      const left = tasksOf(entry.notes).filter((task) => !task.done).length;
      const canvas = h("canvas", { "aria-hidden": "true" });
      // Teal is the user, also in a meeting where they did not speak.
      const tones = voices[0] === "Me" ? TONES : TONES.slice(1);
      const row = h(
        "button",
        { type: "button", class: "meeting", onClick: () => open("meetings", entry.id) },
        h(
          "span",
          { class: "meeting-what" },
          h("strong", { dir: "auto" }, entry.title),
          h(
            "span",
            { class: "facts" },
            [`${day(entry.created_ms)}, ${time(entry.created_ms)}`, length(entry.duration_ms), voices.length > 0 && voices.map(spokenName).join(", ")]
              .filter(Boolean)
              .join(" · "),
          ),
        ),
        canvas,
        h("span", { class: "meeting-tasks" }, left > 0 ? `${left} open` : ""),
      );
      return { row, draw: () => drawStrip(canvas, strip, tones) };
    });
    fill(
      list,
      rows.map(({ row }) => row),
    );
    redraw = () => rows.forEach(({ draw }) => draw());
    redraw();
  }

  function drawTasks() {
    redraw = () => {};
    const groups = meetings.map((entry) => [entry, tasksOf(entry.notes)]).filter(([, tasks]) => tasks.length > 0);
    // Meetings with something left to do come first.
    const isOpen = ([, tasks]) => tasks.some((task) => !task.done);
    fill(
      list,
      groups.length === 0 && h("div", { class: "empty" }, h("p", {}, "No meeting has any action items.")),
      [...groups.filter(isOpen), ...groups.filter((group) => !isOpen(group))].map(([entry, tasks]) =>
        h(
          "section",
          { class: "task-group" },
          h(
            "button",
            { type: "button", class: "task-meeting", onClick: () => open("meetings", entry.id) },
            h("strong", { dir: "auto" }, entry.title),
            h("span", { class: "facts" }, day(entry.created_ms)),
          ),
          h("ul", { class: "tasks" }, tasks.map((task) => taskItem(entry, task, drawList))),
        ),
      ),
    );
  }

  async function load() {
    const [entries, unfinished, found] = await Promise.all([
      call("list_history", { search: "", kind: "meeting", limit: MOST, offset: 0 }),
      call("unfinished_meetings"),
      call("meeting_overviews"),
    ]);
    meetings = entries;
    overviews = found;
    drawWaiting(unfinished);
    drawList();
  }

  drawHead();
  drawLive();
  drawWork();
  load();

  const resized = new ResizeObserver(() => redraw());
  resized.observe(list);
  const stops = [
    watch("meeting", () => {
      drawLive();
      drawWork();
      if (["done", "failed"].includes(state.meeting.work.state)) {
        load();
      }
    }),
    watch("history", load),
    watch("config", () => {
      drawWork();
      redraw();
    }),
  ];
  return () => {
    stopLive?.();
    resized.disconnect();
    stops.forEach((stop) => stop());
  };
}

/** A meeting while it is recorded. Returns what ends the view. */
function recordingView(container, attempt) {
  const { recording } = state.meeting;
  const elapsed = h("time", {}, "0:00");
  const strip = h("canvas", { "aria-hidden": "true" });
  const flags = h("div", { class: "live-flags" });
  const warning = h("p", { class: "notice" }, recording.notice);
  const boosted = h("span", { class: "facts" });
  const lane = (name, tone) => {
    const canvas = h("canvas", { "aria-hidden": "true" });
    const share = h("span", {});
    return { name, canvas, share, wave: null, tone, spoken: 0, heard: 0 };
  };
  const mine = lane("You", "--voice-0");
  const theirs = lane("The others", "--voice-1");
  const lanes = [recording.microphone && mine, recording.system && theirs].filter(Boolean);

  /** For each second: 0 for nobody, 1 for the user, 2 for the others. */
  let seconds = [];
  let marks = [...(recording.marks ?? [])];
  let now = 0;
  let last = 0;

  const title = h("input", {
    type: "text",
    class: "title-input",
    value: recording.title,
    "aria-label": "Title of the meeting",
    maxLength: 120,
    dir: "auto",
    onChange: (event) => attempt("set_meeting_title", { title: event.target.value.trim() || recording.title }),
    onKeydown: (event) => event.key === "Enter" && event.target.blur(),
  });

  fill(
    container,
    h(
      "div",
      { class: "live-head" },
      h("span", { class: "live-dot", "aria-hidden": "true" }),
      title,
      elapsed,
      button("Mark this moment", mark, { symbol: "flag", title: "Finds this place again in the transcript" }),
      button("End meeting", () => attempt("stop_meeting"), { kind: "primary" }),
    ),
    h(
      "div",
      { class: "live-lanes" },
      lanes.map(({ name, share, canvas, tone }) => [
        h("div", { class: "lane-name", vars: { "--voice": `var(${tone})` } }, h("strong", {}, name), share),
        canvas,
      ]),
      h("div", { class: "lane-name" }, h("span", {}, "So far")),
      h("div", { class: "live-strip" }, strip, flags),
    ),
    h("div", { class: "live-foot" }, warning, boosted, h("span", { class: "facts" }, recording.system ? "Everything the computer plays is recorded. Let everyone know." : "Only your microphone is recorded.")),
  );
  for (const each of lanes) {
    each.wave = createWave(each.canvas, { tone: each.tone });
    each.wave.listen();
  }

  async function mark() {
    const at = await attempt("mark_meeting");
    if (at !== null) {
      marks.push(at);
      drawStripNow();
      toast(`Marked at ${clock(at)}`);
    }
  }

  function drawStripNow() {
    // A short meeting does not stretch over the whole width.
    const parts = [...seconds, ...Array(Math.max(0, 120 - seconds.length)).fill(0)];
    drawStrip(strip, parts, ["--voice-0", "--voice-1"]);
    fill(
      flags,
      marks.map((at) => h("span", { class: "mark-flag", title: `Marked at ${clock(at)}`, vars: { "--at": at / 1000 / parts.length } })),
    );
  }

  function drawShares() {
    const total = mine.spoken + theirs.spoken;
    for (const each of lanes) {
      each.share.textContent = total > 5 ? `${Math.round((each.spoken / total) * 100)}%` : "";
    }
  }

  /** Better now than after an hour. */
  function drawWarning() {
    warning.textContent = recording.notice || (
      recording.microphone && now > SILENT_S && mine.heard === 0
        ? "Nothing has come from your microphone so far. Is it muted?"
        : recording.system && now > 60 && theirs.heard === 0
          ? "The computer has not played anything so far. Are the others on another device?"
          : ""
    );
  }

  function onLevels({ seconds: at, microphone, system, boost }) {
    const step = Math.min(1, Math.max(0, at - now));
    now = at;
    elapsed.textContent = clock(at * 1000);
    for (const [each, level] of [
      [mine, microphone],
      [theirs, system],
    ]) {
      each.wave?.push(level);
      if (level > 0.03) {
        each.heard = at;
      }
      if (level > VOICE) {
        each.spoken += step;
      }
    }
    boosted.textContent = boost >= 3 ? `Your microphone is quiet, boosted by ${Math.round(boost)} dB.` : "";
    const index = Math.floor(at);
    const loudest = microphone >= system ? 1 : 2;
    const voice = Math.max(microphone, system) > VOICE ? loudest : 0;
    while (seconds.length <= index) {
      seconds.push(0);
    }
    seconds[index] ||= voice;
    if (index !== last) {
      last = index;
      drawStripNow();
      drawShares();
      drawWarning();
    }
  }

  // The window may have been closed for a while.
  call("meeting_so_far").then((past) => {
    if (past.length > seconds.length) {
      seconds = past.map(([microphone, system]) => (Math.max(microphone, system) > VOICE ? (microphone >= system ? 1 : 2) : 0));
      mine.spoken = seconds.filter((voice) => voice === 1).length;
      theirs.spoken = seconds.filter((voice) => voice === 2).length;
      mine.heard = seconds.lastIndexOf(1) + 1;
      theirs.heard = seconds.lastIndexOf(2) + 1;
    }
    drawStripNow();
    drawShares();
  });

  const stop = watch("meeting-level", onLevels);
  return () => {
    stop();
    lanes.forEach(({ wave }) => wave.stop());
    container.replaceChildren();
  };
}
