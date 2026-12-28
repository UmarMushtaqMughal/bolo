// What the pages show. One object, changed by events from the program.

import { call, on } from "./bridge.js";
import { toast } from "./dom.js";

export const state = {
  dictation: { stage: "idle", mode: "", message: "", hands_free: false },
  preview: "",
  last: null,
  install: null,
  /** By how many decibels a quiet microphone was made louder the last time. */
  boost: 0,
};

const listeners = new Map();

/** Run `listener` whenever `topic` changes. Returns a function that stops it. */
export function watch(topic, listener) {
  if (!listeners.has(topic)) {
    listeners.set(topic, new Set());
  }
  listeners.get(topic).add(listener);
  return () => listeners.get(topic).delete(listener);
}

function changed(topic, detail) {
  for (const listener of listeners.get(topic) ?? []) {
    listener(detail);
  }
}

export async function deleteEntry(id) {
  await call("delete_entry", { id });
  if (state.last?.id === id) {
    state.last = null;
  }
  changed("history");
}

export async function load() {
  Object.assign(state, await call("snapshot"));
}

/** Save a changed copy of the settings. Problems are shown, and thrown so the
    caller can put its control back. */
export function saveConfig(change) {
  // Each edit starts with the last accepted config, not a stale snapshot from
  // before another page saved. A failed write must not block future edits.
  const write = pending.then(() => persist(change));
  pending = write.catch(() => {});
  return write;
}

let pending = Promise.resolve();
export const configSaved = () => pending;

async function persist(change) {
  const next = structuredClone(state.config);
  change(next);
  try {
    state.config = await call("save_config", { config: next });
    changed("config");
  } catch (problem) {
    toast(String(problem), "problem");
    throw problem;
  }
}

/** Windows asks the user. After a yes this window closes and a new one opens. */
export async function restartAsAdministrator() {
  try {
    await call("restart_as_administrator");
  } catch (problem) {
    toast(String(problem), "problem");
  }
}

export async function refreshModels() {
  state.models = await call("models");
  changed("models");
}

export function listen() {
  on("dictation", (update) => {
    switch (update.type) {
      case "stage":
        state.dictation = update;
        if (update.stage === "recording") {
          state.preview = "";
          state.boost = 0;
        }
        changed("dictation");
        break;
      case "level":
        state.boost = update.boost;
        changed("level", update);
        break;
      case "preview":
        state.preview = update.text;
        changed("preview");
        break;
      case "finished":
        state.last = update.entry;
        changed("history");
        break;
      case "speech":
        state.speech = update.status;
        changed("status");
        break;
    }
  });
  on("language", (status) => {
    state.language = status;
    changed("status");
  });
  on("hardware", (hardware) => {
    state.hardware = hardware;
    changed("status");
    refreshModels();
  });
  on("jobs", (jobs) => {
    const finished = (list) => list.filter((job) => job.state === "done").length;
    const isNew = finished(jobs) > finished(state.jobs);
    state.jobs = jobs;
    changed("jobs");
    if (isNew) {
      changed("history");
    }
  });
  on("meeting", (meeting) => {
    state.meeting = meeting;
    changed("meeting");
  });
  on("meeting-level", (levels) => changed("meeting-level", levels));
  on("microphone-test", (levels) => changed("microphone-test", levels));
  on("microphone-test-ended", (id) => changed("microphone-test-ended", id));
  on("history", () => changed("history"));
  on("config", (config) => {
    state.config = config;
    changed("config");
  });
  on("problems", (problems) => {
    state.problems = problems;
    changed("problems");
  });
  on("out-of-reach", (program) => {
    state.out_of_reach = program;
    changed("out-of-reach");
  });
  on("install", (event) => {
    if (event.state === "progress") {
      state.install = event;
    } else {
      // After one of several models, the next one is on its way already.
      if (event.state !== "installed") {
        state.install = null;
      }
      if (event.state === "failed" && event.message !== "cancelled") {
        toast(event.message, "problem");
      }
      refreshModels();
    }
    changed("install");
  });
  on("update", (update) => {
    state.update = update;
    changed("update");
  });
}
