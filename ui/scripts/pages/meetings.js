import { call } from "../bridge.js";
import { clock, fill, h, icon, length, megabytes, row, toast, toggle, when } from "../dom.js";
import { createMark } from "../mark.js";
import { saveConfig, state, watch } from "../store.js";

export function render(container, { open }) {
  const stage = h("section", { class: "sheet meeting" });
  const work = h("section", { class: "sheet meeting-work" });
  const options = h("section", { class: "sheet rows" });
  const past = h("div", { class: "entries" });
  const waiting = h("div", {});
  let meters = null;
  let wasRecording = null;

  container.append(h("div", { class: "page-head" }, h("h1", {}, "Meetings")), stage, work, waiting, options, past);

  function defaultTitle() {
    const date = new Date();
    return `Meeting, ${date.toLocaleDateString([], { day: "numeric", month: "short" })} ${date.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" })}`;
  }

  async function attempt(command, parameters) {
    try {
      await call(command, parameters);
    } catch (problem) {
      toast(String(problem), "problem");
    }
  }

  /** The recording, or the form that starts one. */
  function drawStage() {
    const { recording } = state.meeting;
    // Progress on an older meeting must not wipe out a title being typed.
    if (wasRecording === Boolean(recording)) {
      return;
    }
    wasRecording = Boolean(recording);
    options.hidden = wasRecording;
    meters = null;
    if (recording) {
      const mine = createMark(74);
      const theirs = createMark(74);
      mine.setState("listening");
      theirs.setState("listening");
      const time = h("time", { class: "elapsed" }, "0:00");
      meters = { mine, theirs, time };
      fill(
        stage,
        h(
          "div",
          { class: "recording" },
          h("div", { class: "voice" }, mine.element, h("span", {}, "You")),
          time,
          h("div", { class: "voice" }, theirs.element, h("span", {}, "The others")),
        ),
        recording.notice && h("p", { class: "notice" }, recording.notice),
        h("button", { type: "button", class: "button primary", onClick: () => attempt("stop_meeting") }, "End meeting"),
      );
      return;
    }
    const title = h("input", { type: "text", value: defaultTitle(), "aria-label": "Title of the meeting" });
    fill(
      stage,
      h("p", { class: "lead" }, "Record a call without a bot"),
      h(
        "p",
        { class: "quiet" },
        "Works with Zoom, Meet, Teams, WhatsApp or anything else you can hear. Everything your computer plays is recorded, so let everyone know.",
      ),
      h(
        "div",
        { class: "start" },
        title,
        h(
          "button",
          { type: "button", class: "button primary", onClick: () => attempt("start_meeting", { title: title.value }) },
          "Start recording",
        ),
      ),
    );
  }

  /** What happens to the meetings recorded before. */
  function drawWork() {
    const current = state.meeting.work;
    work.hidden = current.state === "idle";
    switch (current.state) {
      case "working":
        fill(
          work,
          h(
            "div",
            { class: "job-text" },
            h("strong", {}, `${current.step}…`),
            h("progress", { max: 1, value: current.share || undefined, "aria-label": current.step }),
            h("p", {}, "You can keep dictating. This waits while you speak."),
          ),
          h("button", { type: "button", class: "button", onClick: () => call("cancel_meeting") }, "Stop for now"),
        );
        break;
      case "done":
        fill(
          work,
          h("p", {}, current.notice ?? "The last meeting is ready."),
          h("button", { type: "button", class: "button", onClick: () => open("history", current.entry_id) }, "Open"),
        );
        break;
      case "failed":
        fill(work, h("p", { class: "notice" }, current.message));
        break;
    }
  }

  function drawOptions() {
    const { meetings } = state.config;
    const speakers = state.models.find((model) => model.id === "speakers");
    const set = (name) => (value) => saveConfig((config) => (config.meetings[name] = value)).catch(drawOptions);
    fill(
      options,
      row(
        "Record the other side",
        "Captures what your computer plays, so their voices are recorded too.",
        toggle("Record the other side", meetings.capture_system_audio, set("capture_system_audio")),
      ),
      row(
        "Write notes afterwards",
        "A summary with decisions and action items, written by the language model on this computer.",
        toggle("Write notes afterwards", meetings.summarize, set("summarize")),
      ),
      row(
        "Your name",
        "So the notes can say who promised what. Like everything else, it stays on this computer.",
        h("input", {
          type: "text",
          value: meetings.my_name,
          placeholder: state.account_name ?? "Me",
          "aria-label": "Your name in the notes",
          maxLength: 40,
          onChange: (event) => set("my_name")(event.target.value.trim()),
        }),
      ),
      row(
        "Tell the others apart",
        speakers?.installed
          ? "Labels remote voices as Speaker 1, Speaker 2 and so on."
          : `Labels remote voices as Speaker 1, Speaker 2 and so on. Needs a ${megabytes(speakers.bytes)} model.`,
        speakers?.installed
          ? toggle("Tell the others apart", meetings.detect_speakers, set("detect_speakers"))
          : h(
              "button",
              { type: "button", class: "button", onClick: () => attempt("install_model", { id: "speakers" }) },
              state.install?.wanted === "speakers" ? "Downloading…" : "Download",
            ),
      ),
      row(
        "Keep the recordings",
        "Off deletes the audio once the transcript is saved.",
        toggle("Keep the recordings", meetings.keep_audio, set("keep_audio")),
      ),
    );
  }

  async function drawPast() {
    const [entries, unfinished] = await Promise.all([
      call("list_history", { search: "", kind: "meeting", limit: 30, offset: 0 }),
      call("unfinished_meetings"),
    ]);
    fill(
      waiting,
      ...unfinished.map((recording) =>
        h(
          "section",
          { class: "sheet waiting" },
          h(
            "p",
            {},
            `A recording from ${when(recording.created_ms)} (${length(recording.duration_ms)}) was never transcribed.`,
          ),
          h(
            "button",
            {
              type: "button",
              class: "button",
              onClick: () => attempt("resume_meeting", { folder: recording.folder }),
            },
            "Transcribe it",
          ),
        ),
      ),
    );
    fill(
      past,
      ...entries.map((entry) =>
        h(
          "article",
          { class: "entry" },
          h(
            "button",
            { type: "button", class: "entry-open", onClick: () => open("history", entry.id) },
            h("strong", { dir: "auto" }, icon("meetings", 16), entry.title),
            h("span", { class: "entry-text", dir: "auto" }, entry.final_text || "(nothing was said)"),
            h("span", { class: "entry-facts" }, `${when(entry.created_ms)}, ${length(entry.duration_ms)}`),
          ),
        ),
      ),
    );
  }

  drawStage();
  drawWork();
  drawOptions();
  drawPast();
  const stops = [
    watch("meeting", () => {
      drawStage();
      drawWork();
      if (["done", "failed"].includes(state.meeting.work.state)) {
        drawPast();
      }
    }),
    watch("meeting-level", (levels) => {
      if (meters) {
        meters.mine.setLevel(levels.microphone);
        meters.theirs.setLevel(levels.system);
        meters.time.textContent = clock(levels.seconds * 1000);
      }
    }),
    watch("models", drawOptions),
    watch("install", drawOptions),
  ];
  return () => stops.forEach((stop) => stop());
}
