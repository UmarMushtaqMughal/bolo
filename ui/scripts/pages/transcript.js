// A meeting or a file: who spoke when, the notes, and every word.

import { call, recordingAddress } from "../bridge.js";
import {
  askForText,
  button,
  clock,
  confirmAction,
  debounce,
  fill,
  h,
  icon,
  iconButton,
  length,
  openMenu,
  tabs,
  toast,
  when,
} from "../dom.js";
import { copy, exportButton } from "../entries.js";
import { inline, markdown } from "../markdown.js";
import { partsOf, tasksOf, withTask } from "../notes.js";
import { deleteEntry, state, watch } from "../store.js";
import { createPlayer, createTimeline, ME, spokenName, voicesOf } from "../timeline.js";

/** What one person says without a longer pause is one paragraph. */
const PARAGRAPH_GAP_MS = 6000;
const PARAGRAPH_LENGTH = 520;

/** Returns what has to be called when the page is left. */
export function showTranscript(container, id, { head, onBack }) {
  let data = null;
  let timeline = null;
  let player = null;
  let view = "";
  let alone = null;
  let search = "";
  let editing = false;
  let isGone = false;
  /** The pieces of the transcript on the screen, with their times. */
  let pieces = [];
  let active = null;

  const over = h("div", {});
  const tabline = h("div", {});
  const body = h("div", { class: "transcript-body" });

  const attempt = async (command, parameters) => {
    try {
      return await call(command, parameters);
    } catch (problem) {
      toast(String(problem), "problem");
      throw problem;
    }
  };

  async function load() {
    try {
      const [opened, loudness] = await Promise.all([call("open_entry", { id }), call("recording_loudness", { id })]);
      if (isGone) {
        return;
      }
      data = { ...opened, loudness, voices: voicesOf(opened.segments) };
    } catch (problem) {
      toast(String(problem), "problem");
      onBack();
      return;
    }
    view ||= data.entry.kind === "meeting" && data.segments.length > 0 ? "notes" : "transcript";
    container.replaceChildren(over, tabline, body);
    draw();
  }

  function draw() {
    drawHead();
    drawOver();
    drawTabs();
    drawBody();
  }

  // ---- The line at the top ------------------------------------------------

  function drawHead() {
    const { entry, segments } = data;
    const isMeeting = entry.kind === "meeting";
    const title = h("input", {
      type: "text",
      class: "title-input",
      value: entry.title,
      "aria-label": "Title",
      maxLength: 120,
      dir: "auto",
      onChange: async (event) => {
        const next = event.target.value.trim();
        if (next && next !== entry.title) {
          try {
            await call("rename_entry", { id, title: next });
            entry.title = next;
          } catch (problem) {
            toast(String(problem), "problem");
          }
        }
        event.target.value = entry.title;
      },
      onKeydown: (event) => event.key === "Enter" && event.target.blur(),
    });
    const copies = button("Copy", (event) => {
      if (!isMeeting || !entry.notes) {
        copy(entry.final_text);
        return;
      }
      openMenu(
        event.currentTarget,
        [
          { label: "Notes", action: () => copy(entry.notes) },
          { label: "Transcript", action: () => copy(asText(segments)) },
        ],
        { end: true },
      );
    }, { symbol: "copy" });
    const save = exportButton(id, segments.length > 0);
    const more = iconButton("more", "More", (event) =>
      openMenu(
        event.currentTarget,
        [
          isMeeting && segments.length > 0 && { label: entry.notes ? "Write the notes again" : "Write notes", symbol: "retry", action: writeNotes },
          isMeeting && entry.notes && { label: "Edit the notes", symbol: "edit", action: editNotes },
          { label: "Delete", symbol: "trash", danger: true, action: remove },
        ].filter(Boolean),
        { end: true },
      ),
    );
    head({ title, back: onBack, actions: [copies, save, more] });
  }

  const asText = (segments) => segments.map((segment) => `${spokenName(segment.speaker)}: ${segment.text}`).join("\n");

  async function remove() {
    const { entry, recording } = data;
    const what = entry.kind === "meeting" ? "this meeting with its notes" : "this transcript";
    if (await confirmAction(`Delete ${what}${recording ? " and its recording" : ""}? This cannot be undone.`, "Delete")) {
      try {
        await deleteEntry(id);
        onBack();
      } catch (problem) {
        toast(String(problem), "problem");
      }
    }
  }

  // ---- Who spoke when -----------------------------------------------------

  function drawOver() {
    const { entry, segments, voices, loudness, marks, recording } = data;
    timeline?.stop();
    player?.stop();
    timeline = null;
    player = null;
    const facts = [when(entry.created_ms), entry.duration_ms > 0 && length(entry.duration_ms), entry.model];
    const duration = Math.max(entry.duration_ms, segments.at(-1)?.end_ms ?? 0);
    if (segments.length > 0 && duration > 0) {
      timeline = createTimeline({ segments, voices, duration, loudness, marks, onSeek: seek, onVoice: chooseVoice });
      if (recording) {
        player = createPlayer(recordingAddress(id), duration, follow);
      }
    }
    fill(
      over,
      h("p", { class: "facts" }, facts.filter(Boolean).join(" · ")),
      entry.notice && h("p", { class: "notice" }, entry.notice),
      timeline && h("section", { class: "overview" }, timeline.element, player?.element),
    );
  }

  function chooseVoice(voice, anchor) {
    const isAlone = alone === voice.name;
    openMenu(anchor, [
      ...(voice.name === ME ? [] : [{ label: "Rename", symbol: "edit", action: () => rename(voice) }]),
      {
        label: isAlone ? "Show everyone" : `Show only ${spokenName(voice.name)}`,
        symbol: "meetings",
        action: () => {
          alone = isAlone ? null : voice.name;
          view = "transcript";
          drawTabs();
          drawBody();
        },
      },
    ]);
  }

  async function rename(voice) {
    const name = await askForText(`Who is ${spokenName(voice.name)}?`, spokenName(voice.name), "Rename");
    if (name && name !== voice.name) {
      await attempt("rename_speaker", { id, from: voice.name, to: name });
      alone = null;
      load();
    }
  }

  function seek(ms) {
    if (player) {
      player.seek(ms);
    } else {
      follow(ms, false);
    }
    const piece = pieces.findLast(({ segment }) => segment.start_ms <= ms) ?? pieces[0];
    piece?.element.scrollIntoView({ block: "center", behavior: "smooth" });
  }

  /** Show which words are heard at this moment. */
  function follow(ms, isPlaying) {
    timeline?.place(ms);
    const next = pieces.findLast(({ segment }) => segment.start_ms <= ms && segment.end_ms + 400 >= ms) ?? null;
    if (next === active) {
      return;
    }
    active?.element.classList.remove("now");
    next?.element.classList.add("now");
    active = next;
    if (isPlaying && next) {
      const { top, bottom } = next.element.getBoundingClientRect();
      if (top < 60 || bottom > innerHeight - 40) {
        next.element.scrollIntoView({ block: "center", behavior: "smooth" });
      }
    }
  }

  // ---- Notes and transcript ------------------------------------------------

  function drawTabs() {
    const isMeeting = data.entry.kind === "meeting";
    fill(
      tabline,
      isMeeting &&
        data.segments.length > 0 &&
        tabs(
          "View",
          [
            ["notes", "Notes"],
            ["transcript", "Transcript"],
          ],
          view,
          (next) => {
            view = next;
            drawBody();
          },
        ),
    );
  }

  function drawBody() {
    pieces = [];
    active = null;
    if (view === "notes") {
      drawNotes();
    } else if (data.segments.length > 0) {
      drawWords();
    } else {
      fill(body, h("p", { class: "reading", dir: "auto" }, data.entry.final_text || "(nothing was said)"));
    }
  }

  function drawNotes() {
    const { entry, segments, marks } = data;
    if (editing) {
      const field = h("textarea", { class: "notes-field", value: entry.notes, spellcheck: false, "aria-label": "Notes" });
      fill(
        body,
        field,
        h(
          "div",
          { class: "buttons" },
          button("Save", async () => {
            await attempt("save_notes", { id, notes: field.value });
            entry.notes = field.value;
            editing = false;
            drawBody();
          }, { kind: "primary" }),
          button("Cancel", () => {
            editing = false;
            drawBody();
          }),
        ),
      );
      field.focus();
      return;
    }
    if (!entry.notes) {
      fill(
        body,
        h(
          "div",
          { class: "empty" },
          h("h2", {}, "No notes yet"),
          h("p", {}, "The language model can write a summary with decisions, action items and open questions."),
          button("Write notes", writeNotes, { kind: "primary" }),
        ),
      );
      return;
    }
    const parts = partsOf(entry.notes);
    if (!parts) {
      fill(body, markdown(entry.notes));
      return;
    }
    const list = (title, items, nothing) =>
      h(
        "section",
        {},
        h("h2", {}, title),
        items.length > 0
          ? h("ul", { class: "points" }, items.map((item) => h("li", { dir: "auto" }, inline(item))))
          : h("p", { class: "facts" }, nothing),
      );
    const tasks = tasksOf(entry.notes);
    fill(
      body,
      parts.warnings.map((warning) => h("p", { class: "notice" }, inline(warning))),
      h(
        "div",
        { class: "notes" },
        h(
          "div",
          {},
          h("section", { class: "summary" }, h("h2", {}, "Summary"), parts.summary.map((text) => h("p", { class: "reading", dir: "auto" }, inline(text)))),
          list("Decisions", parts.decisions, "None were made."),
          list("Open questions", parts["open questions"], "None are left."),
        ),
        h(
          "div",
          {},
          h(
            "section",
            {},
            h("h2", {}, "Action items"),
            tasks.length > 0
              ? h("ul", { class: "tasks" }, tasks.map((task) => taskItem(entry, task, drawBody)))
              : h("p", { class: "facts" }, "Nobody promised anything."),
          ),
          marks.length > 0 &&
            h(
              "section",
              {},
              h("h2", {}, "Marked moments"),
              h(
                "ul",
                { class: "marks" },
                marks.map((at) =>
                  h(
                    "li",
                    {},
                    h("button", { type: "button", class: "moment", onClick: () => openAt(at) }, icon("flag", 13), clock(at)),
                    h("span", { dir: "auto" }, segments.findLast((segment) => segment.start_ms <= at + 1500)?.text ?? ""),
                  ),
                ),
              ),
            ),
        ),
      ),
    );
  }

  function openAt(ms) {
    view = "transcript";
    alone = null;
    search = "";
    drawTabs();
    drawBody();
    seek(ms);
  }

  function editNotes() {
    view = "notes";
    editing = true;
    drawTabs();
    drawBody();
  }

  async function writeNotes() {
    view = "notes";
    editing = false;
    drawTabs();
    fill(body, h("div", { class: "empty" }, h("h2", {}, "Writing the notes"), h("p", {}, "This takes a minute or two for a long meeting."), h("progress", {})));
    await call("rewrite_notes", { id }).catch((problem) => toast(String(problem), "problem"));
    if (!isGone) {
      load();
    }
  }

  function drawWords() {
    const { voices } = data;
    const words = h("div", { class: "turns" });
    const count = h("span", { class: "facts" });
    const isSeveral = voices.length > 1;
    const field = h("input", {
      type: "search",
      placeholder: "Search in this transcript",
      "aria-label": "Search in this transcript",
      value: search,
      onInput: debounce((event) => {
        search = event.target.value;
        list();
      }, 120),
    });

    function list() {
      const wanted = search.trim().toLowerCase();
      const shown = data.segments.filter(
        (segment) => (alone === null || segment.speaker === alone) && (!wanted || segment.text.toLowerCase().includes(wanted)),
      );
      pieces = [];
      active = null;
      count.textContent = wanted ? `${shown.length} found` : "";
      fill(words, paragraphs(shown).map((turn) => paragraph(turn, wanted, isSeveral)));
      if (shown.length === 0) {
        words.append(h("p", { class: "quiet" }, "Nothing matches that."));
      }
    }

    function paragraph(turn, wanted, isNamed) {
      const voice = voices.find((candidate) => candidate.name === turn[0].speaker);
      return h(
        "article",
        { class: "turn", vars: { "--voice": `var(${voice.tone})` } },
        h("button", { type: "button", class: "moment", title: "Go there", onClick: () => seek(turn[0].start_ms) }, clock(turn[0].start_ms)),
        h(
          "div",
          {},
          isNamed && h("strong", { class: "speaker", dir: "auto" }, spokenName(voice.name)),
          h(
            "p",
            { class: "reading", dir: "auto" },
            turn.map((segment) => {
              const element = h("span", { onClick: () => !String(getSelection()) && seek(segment.start_ms) }, marked(segment.text, wanted), " ");
              pieces.push({ segment, element });
              return element;
            }),
          ),
        ),
      );
    }

    fill(
      body,
      h(
        "div",
        { class: "tools" },
        h("label", { class: "search" }, icon("search", 15), field),
        count,
        alone !== null &&
          button(
            `Only ${spokenName(alone)}`,
            () => {
              alone = null;
              drawBody();
            },
            { symbol: "close" },
          ),
      ),
      words,
    );
    list();
  }

  // The theme may have changed.
  const stops = [watch("config", () => timeline?.draw())];
  function onKey(event) {
    const isTyping = event.target.closest?.("input, textarea, select, button, dialog, .menu");
    if (event.code === "Space" && player && !isTyping) {
      event.preventDefault();
      player.toggle();
    }
  }
  window.addEventListener("keydown", onKey);
  head({ title: "", back: onBack });
  load();
  return () => {
    isGone = true;
    window.removeEventListener("keydown", onKey);
    timeline?.stop();
    player?.stop();
    stops.forEach((stop) => stop());
  };
}

/** One after the other, what somebody says is one paragraph. */
function paragraphs(segments) {
  const turns = [];
  let size = 0;
  for (const segment of segments) {
    const turn = turns.at(-1);
    const before = turn?.at(-1);
    size += segment.text.length;
    if (before && before.speaker === segment.speaker && segment.start_ms - before.end_ms < PARAGRAPH_GAP_MS && size < PARAGRAPH_LENGTH) {
      turn.push(segment);
    } else {
      size = segment.text.length;
      turns.push([segment]);
    }
  }
  return turns;
}

/** The text with every place where it says `wanted`. */
function marked(text, wanted) {
  if (!wanted) {
    return text;
  }
  const parts = [];
  const lower = text.toLowerCase();
  let from = 0;
  for (let at = lower.indexOf(wanted); at >= 0; at = lower.indexOf(wanted, from)) {
    parts.push(text.slice(from, at), h("mark", {}, text.slice(at, at + wanted.length)));
    from = at + wanted.length;
  }
  return [...parts, text.slice(from)];
}

/** A task that can be ticked. The notes keep it. */
export function taskItem(entry, task, onChange) {
  const box = h("input", {
    type: "checkbox",
    checked: task.done,
    onChange: async () => {
      const notes = withTask(entry.notes, task.line, box.checked);
      try {
        await call("save_notes", { id: entry.id, notes });
        entry.notes = notes;
      } catch (problem) {
        toast(String(problem), "problem");
      }
      onChange();
    },
  });
  const isMine = task.owner === (state.config.meetings.my_name || state.account_name || "Me");
  return h(
    "li",
    { class: task.done ? "done" : "" },
    h(
      "label",
      {},
      box,
      h(
        "span",
        {},
        h("span", { dir: "auto" }, inline(task.text)),
        h("small", {}, task.owner && h("b", { class: isMine ? "mine" : "" }, isMine ? "You" : task.owner), task.owner && task.due && ", ", task.due),
      ),
    ),
  );
}
