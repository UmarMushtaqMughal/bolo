// Sample data for working on the interface in an ordinary browser. Serve this
// folder and open index.html. ?page=history opens a page, ?scene=setup shows the
// first start, ?scene=recording a dictation, ?scene=trouble a program where the
// key does nothing and a full graphics card, ?theme=light or dark the colours.
// overlay.html is what drops from the top of the screen, with ?design=mini the
// small one, and with ?scene=recording or failed something to show.
// update.html asks about a new version, with ?scene=stuck that cannot be
// installed. The program itself never loads this file.

import { loudness } from "./voice.js";

const options = new URLSearchParams(location.search);
const scene = options.get("scene") ?? "";
const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const GB = 2 ** 30;

const mode = (id, name, description, kind, prompt = "", more = {}) => ({
  id,
  name,
  description,
  kind,
  prompt,
  examples: [],
  context: "none",
  keep_language: false,
  apps: [],
  ...more,
});

const config = {
  version: 3,
  hotkeys: { dictate: "RightCtrl", behavior: "hold", next_mode: "Ctrl+Shift+M", paste_last: "" },
  audio: { microphone: null, max_seconds: 600, auto_stop_silence_ms: 0, sounds: true },
  speech: {
    model: "",
    language: "auto",
    device: "auto",
    go_first: true,
    threads: 0,
    window_seconds: 15,
    transcribe_during_pauses: true,
    hint_vocabulary: false,
    unload_after_minutes: 0,
  },
  llm: {
    provider: "built_in",
    model: "",
    ollama_url: "http://127.0.0.1:11434",
    ollama_model: "",
    llama_cpp_url: "http://127.0.0.1:8080",
    device: "auto",
    timeout_ms: 12000,
    strict: true,
    unload_after_minutes: 20,
  },
  network: { allow_lan: false },
  output: { method: "paste", restore_clipboard: true, restore_delay_ms: 350, trailing_space: true, apps: [] },
  history: { enabled: true, keep_days: 0, keep_audio: false },
  meetings: { capture_system_audio: true, detect_speakers: false, summarize: true, my_name: "", notes_prompt: "", keep_audio: true },
  interface: {
    theme: options.get("theme") ?? "system",
    overlay_design: options.get("design") ?? "orb",
    overlay: options.get("edge") ?? "top",
    live_preview: true,
    glass: true,
    start_hidden: false,
    start_with_system: false,
  },
  updates: { automatic: true },
  active_mode: "clean",
  modes: [
    mode("raw", "Raw", "Exact words, no rewriting. Fastest.", "raw"),
    mode(
      "clean",
      "Clean",
      "Punctuation, casing and small slips. Same words, same language.",
      "fix",
      "You correct dictated text. The speaker mixes Roman Urdu and English.\nAdd punctuation and capital letters. Remove filler sounds and accidental repeats.\nKeep every other word, its order and its language.",
      {
        examples: [
          {
            spoken: "um can you tell me what is the the capital of france",
            written: "Can you tell me what is the capital of France?",
          },
          {
            spoken: "kya tum ne github pe code push kar diya hai mujhe review karna hai",
            written: "Kya tum ne GitHub pe code push kar diya hai? Mujhe review karna hai.",
          },
        ],
      },
    ),
    mode("email", "Email", "A clear, polite email from rough speech.", "rewrite", "You turn dictated notes into a short, polite email body."),
    mode("chat", "Slack / chat", "Short, friendly message for Slack, Teams or WhatsApp.", "rewrite", "You tidy a dictated chat message.", {
      apps: ["slack.exe"],
    }),
    mode("commit", "Commit / PR note", "A git commit message or pull request note in English.", "rewrite", "You write a git commit message."),
    mode("markdown", "Markdown", "Headings, lists and code formatting from spoken notes.", "rewrite", "You format dictated notes as clean Markdown."),
    mode("english", "To English", "Speak Urdu, get natural English.", "rewrite", "You translate dictated Roman Urdu into natural English."),
    mode("edit", "Edit selection", "Select text, then say how to change it.", "rewrite", "You edit the text given as context.", {
      context: "selection",
    }),
  ],
  vocabulary: {
    terms: ["Ayesha", "Karachi", "PostgreSQL", "TypeScript", "Easypaisa"],
    replacements: [
      { from: "new line", to: "\\n", match_case: false },
      { from: "pg", to: "PostgreSQL", match_case: false },
    ],
  },
};

const isNew = scene === "setup";
const ENGINES = { speech: 19e6, language: 31e6, speakers: 0 };
const model = (id, role, name, summary, languages, license, bytes, memory, more = {}) => ({
  id,
  role,
  name,
  summary,
  languages,
  license,
  bytes,
  memory_mb: memory,
  commercial_use: !license.startsWith("Personal"),
  takes_language: false,
  installed: false,
  missing: more.installed ? 0 : bytes + ENGINES[role],
  recommended: false,
  ...more,
});

const models = [
  model("roman-urdu-turbo", "speech", "Roman Urdu Turbo", "Trained on Pakistani Urdu mixed with English. Writes Roman Urdu directly and handles plain English too.", "Roman Urdu, English, mixed", "Personal and non-commercial use", 619_628_288, 900, { installed: !isNew, recommended: true }),
  model("roman-urdu-turbo-q4", "speech", "Roman Urdu Turbo, smaller", "The same model at a lower precision for computers with little memory.", "Roman Urdu, English, mixed", "Personal and non-commercial use", 536_069_888, 800),
  model("roman-urdu-turbo-q8", "speech", "Roman Urdu Turbo, high precision", "The same model with less compression.", "Roman Urdu, English, mixed", "Personal and non-commercial use", 886_381_920, 1200),
  model("hinglish-apex", "speech", "Hinglish Apex", "Roman output with punctuation, trained on Hindi. The choice for commercial work; it misses some Urdu words.", "Roman Hindi/Urdu, English, mixed", "Apache 2.0", 574_041_195, 850),
  model("whisper-turbo", "speech", "Whisper Large v3 Turbo", "OpenAI's general model for 100 languages. Writes Urdu in Urdu script.", "100 languages", "MIT", 619_628_096, 900, { takes_language: true }),
  model("parakeet-v3", "speech", "Parakeet TDT 0.6B v3", "NVIDIA's fast model for English and other European languages. No Urdu.", "English and 24 European languages", "CC BY 4.0", 485_425_504, 700),
  model("hinglish-swift", "speech", "Hinglish Swift", "A tiny Roman Hindi/Urdu model for old computers. Quick, but makes more mistakes.", "Roman Hindi/Urdu, English", "Apache 2.0", 84_961_984, 250),
  model("speakers", "speakers", "Speaker detection", "Tells the people in a meeting apart. Optional.", "", "OpenMDW 1.1", 108_664_384, 400),
  model("qwen3.5-2b", "language", "Qwen3.5 2B", "Fixes punctuation, casing and slips, and rewrites for email or chat. Light and reliable.", "", "Apache 2.0", 1_280_835_840, 1800, { installed: !isNew, recommended: true }),
  model("qwen3.5-0.8b", "language", "Qwen3.5 0.8B", "For computers with little memory. Good punctuation, but more of its rewrites are rejected.", "", "Apache 2.0", 532_517_120, 900),
  model("qwen3.5-4b", "language", "Qwen3.5 4B", "Better at translation and meeting notes. Needs a GPU with 6 GB or some patience.", "", "Apache 2.0", 2_740_937_888, 3400),
];

const RELEASE = {
  version: "0.2.0",
  notes:
    "**Bolo keeps itself up to date, comes as a Windows package, and lets you choose its models.**\n\n- New versions: once a day Bolo asks GitHub whether there is one, gets it ready and shows you what is new. You choose: install it now, later, or skip that version. *Settings → Updates* switches this off.\n- First start: choose the speech model, the language model (or none) and speaker detection yourself. Those that suit your computer are selected already. You can dictate as soon as the speech model is there, while the rest is still on its way.\n- There is an MSIX installer. Bolo is then a normal Windows app that Windows installs, updates and removes completely.\n- Closing the window leaves Bolo next to the clock, and the first time it says so. *Quit Bolo* in the menu of its icon ends it. With *Start with Windows* it waits there without opening a window.\n- Whisper Large v3 Turbo finds out by itself which language you speak, or you name it in the settings. Before, it took everything for Urdu.",
  published: "2026-12-28T09:12:00Z",
  page: "https://github.com/therajpoots/bolo/releases/tag/v0.2.0",
  bytes: 11_600_000,
};
let update = location.pathname.includes("update")
  ? { supported: true, state: "ready", release: RELEASE, looked_ms: Date.now() }
  : { supported: true, state: "idle", release: null, looked_ms: Date.now() - 5 * HOUR };

let entries = [
  {
    kind: "dictation",
    created_ms: Date.now() - 2 * MINUTE,
    mode: "Clean",
    app: "WhatsApp.exe",
    raw_text: "assalam o alaikum ayesha kal ki meeting 3 baje hai to please time pe aa jana aur wo report bhi le aana",
    final_text: "Assalam o alaikum Ayesha, kal ki meeting 3 baje hai to please time pe aa jana, aur wo report bhi le aana.",
    duration_ms: 7400,
    speech_ms: 780,
    rewrite_ms: 1040,
  },
  {
    kind: "dictation",
    created_ms: Date.now() - 24 * MINUTE,
    mode: "Commit / PR note",
    app: "Code.exe",
    raw_text: "login page pe jo null pointer aa raha tha wo fix kiya hai aur retry ka timeout 5 second se 10 second kar diya",
    final_text: "Fix null pointer on login page and raise retry timeout\n\n- Fix the null pointer error on the login page\n- Increase the retry timeout from 5 to 10 seconds",
    duration_ms: 9100,
    speech_ms: 910,
    rewrite_ms: 1490,
  },
  {
    kind: "meeting",
    created_ms: Date.now() - 3 * HOUR,
    title: "Weekly sync",
    mode: "",
    app: "",
    raw_text: "",
    final_text: "Theek hai, to pehle release ki baat kar lete hain. Backend is ready, sirf payment ka testing reh gaya hai.",
    notes:
      "## Summary\nThe team agreed to release on Thursday. Payments still need a full test on staging.\n\n## Decisions\n- Release on Thursday evening\n\n## Action items\n- [ ] **Bilal**: Test payments on staging (Wednesday)\n- [ ] **Ayesha**: Write the release note\n\n## Open questions\n- Does the support team need training first?",
    duration_ms: 31 * MINUTE,
    speech_ms: 0,
    rewrite_ms: 0,
  },
  {
    kind: "dictation",
    created_ms: Date.now() - 26 * HOUR,
    mode: "To English",
    app: "chrome.exe",
    raw_text: "mera laptop kal se on nahi ho raha pata nahi battery ka masla hai ya charger ka",
    final_text: "My laptop has not been turning on since yesterday. I am not sure whether it is the battery or the charger.",
    duration_ms: 6300,
    speech_ms: 690,
    rewrite_ms: 1210,
  },
  {
    kind: "file",
    created_ms: Date.now() - 50 * HOUR,
    title: "interview-01.m4a",
    mode: "",
    app: "",
    raw_text: "",
    final_text: "Aap ne ye kaam kab shuru kiya tha? Main ne do hazaar unnees mein shuru kiya, pehle sirf ek dukaan thi.",
    duration_ms: 18 * MINUTE,
    speech_ms: 0,
    rewrite_ms: 0,
  },
].map((entry, index) => ({ id: 100 - index, title: "", notes: "", notice: "", source: "", model: "Roman Urdu Turbo", ...entry }));

if (isNew) {
  entries = [];
}

const segments = [
  ["Bilal", "Theek hai, to pehle release ki baat kar lete hain.", 0],
  ["Me", "Backend is ready, sirf payment ka testing reh gaya hai.", 4200],
  ["Bilal", "Main kal tak staging pe test kar loon ga.", 9100],
  ["Me", "Phir Thursday evening ko release karte hain. Ayesha, release note aap likh dein.", 13_400],
].map(([speaker, text, start_ms]) => ({ speaker, text, start_ms, end_ms: start_ms + 3800 }));

const jobs = [
  { id: 1, name: "lecture-04.mp4", path: "D:\\Recordings\\lecture-04.mp4", state: "running", progress: 0.42, message: "Transcribing", entry_id: null },
  { id: 2, name: "voice-note.ogg", path: "D:\\Recordings\\voice-note.ogg", state: "done", progress: 1, message: "Shaam ko milte hain, main office se nikal raha hoon.", entry_id: 96 },
  { id: 3, name: "scan.pdf", path: "D:\\Recordings\\scan.pdf", state: "failed", progress: 0, message: "This file contains no audio.", entry_id: null },
];

const MEETINGS = {
  meeting: { recording: { notice: null }, work: { state: "working", step: "Writing notes", share: 0.6 } },
  done: { recording: null, work: { state: "done", entry_id: 98, notice: null } },
};

const snapshot = () => ({
  version: options.get("version") ?? "(preview)",
  config,
  hardware: {
    os: "Windows 11",
    cpu: "Core i7",
    physical_cores: 8,
    logical_cores: 16,
    memory_total: 32 * GB,
    memory_available: 12 * GB,
    disk_free: 80 * GB,
    gpus: [],
  },
  speech: isNew
    ? { state: "not_installed", model: "", device: "", message: null, notice: null }
    : {
        state: "ready",
        model: "Roman Urdu Turbo",
        device: "NVIDIA T1200 Laptop GPU",
        message: null,
        notice: scene === "trouble" ? "The graphics card is full right now, so speech runs on the processor." : null,
      },
  language: isNew
    ? { state: "not_installed", model: "", device: "", message: null }
    : { state: "ready", model: "Qwen3.5 2B", device: "NVIDIA T1200 Laptop GPU", message: null },
  jobs: isNew ? [] : jobs,
  meeting: MEETINGS[scene] ?? { recording: null, work: { state: "idle" } },
  models,
  permissions: [
    { id: "microphone", name: "Microphone access", state: "granted", explanation: "Desktop apps may use the microphone.", action: "Open settings" },
    { id: "insert", name: "Working in other apps", state: "granted", explanation: "Windows needs no permission for this.", action: "Restart as administrator" },
  ],
  problems: [],
  out_of_reach: scene === "trouble" ? "Taskmgr" : null,
  data_folder: "D:\\Bolo\\data",
  account_name: "Ayesha",
  recommendation: { speech_model: "roman-urdu-turbo", language_model: "qwen3.5-2b", reason: "" },
  update,
});

const handlers = new Map();

export function on(event, handler) {
  handlers.set(event, [...(handlers.get(event) ?? []), handler]);
}

function emit(event, payload) {
  for (const handler of handlers.get(event) ?? []) {
    handler(payload);
  }
}

const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const stage = (name, message = "", mode = "Clean") =>
  emit("dictation", { type: "stage", stage: name, mode, message, hands_free: false });

let recording = null;

function record() {
  const words = "yaar um deployment abhi fail ho gayi hai logs mein timeout aa raha hai main dekh raha hoon".split(" ");
  let time = 0;
  stage("starting", "", options.get("mode") ?? "Clean");
  stage("recording");
  recording = setInterval(() => {
    time += 0.05;
    emit("dictation", { type: "level", level: loudness(time), seconds: time });
    const heard = words.slice(0, Math.floor(time * 2.4)).join(" ");
    if (heard) {
      emit("dictation", { type: "preview", text: heard });
    }
  }, 50);
}

async function finish() {
  clearInterval(recording);
  recording = null;
  stage("transcribing");
  await pause(700);
  stage("rewriting");
  await pause(900);
  const entry = {
    ...entries[0],
    id: entries[0].id + 1,
    created_ms: Date.now(),
    app: "slack.exe",
    raw_text: "yaar um deployment abhi fail ho gayi hai logs mein timeout aa raha hai main dekh raha hoon",
    final_text: "Yaar, deployment abhi fail ho gayi hai, logs mein timeout aa raha hai. Main dekh raha hoon.",
  };
  entries.unshift(entry);
  stage("done");
  emit("dictation", { type: "finished", entry });
  await pause(420);
  emit("leave");
}

const commands = {
  snapshot,
  models: () => models,
  save_config({ config: next }) {
    Object.assign(config, next);
    emit("config", config);
    return config;
  },
  toggle_dictation: () => (recording ? finish() : record()),
  list_history: ({ search, kind, limit, offset }) =>
    entries
      .filter((entry) => !kind || entry.kind === kind)
      .filter((entry) => `${entry.title} ${entry.final_text}`.toLowerCase().includes(search.toLowerCase()))
      .slice(offset, offset + limit),
  open_entry({ id }) {
    const entry = entries.find((candidate) => candidate.id === id);
    return { entry, segments: entry.kind === "dictation" ? [] : segments };
  },
  statistics: () => ({ dictations: isNew ? 0 : 214, words: 5120, spoken_ms: 41 * MINUTE, median_wait_ms: 1700 }),
  microphones: () => [{ id: "array", name: "Microphone Array (Realtek)", is_default: true }],
  permissions: () => snapshot().permissions,
  backdrop: () => ({ native: true, picture: null, placement: null }),
  network_report: () => ({ known: true, enforced: true, processes: 9, local: 3, outside: [], errands: [] }),
  unfinished_meetings: () => [],
  default_mode: ({ id }) => config.modes.find((candidate) => candidate.id === id) ?? null,
  check_shortcut: ({ text }) => text,
  ollama_models: () => ["qwen3.5:2b", "gemma3:4b"],
  export_entry: ({ id, format }) => `D:\\Bolo\\data\\exports\\transcript ${id}.${format}`,
  async try_mode({ text }) {
    await pause(900);
    return { text: `${text[0].toUpperCase()}${text.slice(1)}.`, notice: "", rewrite_ms: 900 };
  },
  async install_models({ ids }) {
    const wanted = ids.map((id) => models.find((candidate) => candidate.id === id));
    const all = wanted.reduce((total, { missing }) => total + missing, 0);
    let before = 0;
    for (const next of wanted) {
      for (let share = 0; share <= 1; share += 0.02) {
        emit("install", {
          state: "progress",
          wanted: next.id,
          id: next.id,
          name: next.name,
          received: next.bytes * share,
          total: next.bytes,
          bytes_per_second: 9e6,
          all_received: before + next.bytes * share,
          all_total: all,
        });
        await pause(90);
      }
      before += next.missing;
      Object.assign(next, { installed: true, missing: 0 });
      emit("install", { state: "installed", id: next.id });
      await pause(300);
    }
    emit("install", { state: "finished" });
  },
  update_status: () => update,
  async look_for_update() {
    const show = (change) => emit("update", (update = { ...update, ...change }));
    show({ state: "looking" });
    await pause(900);
    for (let share = 0; share < 1; share += 0.1) {
      show({ state: "fetching", share, release: RELEASE, looked_ms: Date.now() });
      await pause(150);
    }
    show({ state: "ready" });
  },
  async answer_update({ answer }) {
    if (answer !== "install") {
      return;
    }
    emit("update", (update = { ...update, state: "installing" }));
    await pause(2500);
    emit("update", (update = { ...update, state: "ready" }));
    if (scene === "stuck") {
      throw "The files in D:\\Bolo could not be replaced: Access is denied.";
    }
  },
};

export async function call(command, parameters) {
  return structuredClone(await commands[command]?.(parameters));
}

// Something for the glass to blur: a soft wallpaper behind the page.
const dark =
  config.interface.theme === "dark" ||
  (config.interface.theme === "system" && matchMedia("(prefers-color-scheme: dark)").matches);
document.documentElement.style.background = location.pathname.includes("overlay") ? "" : dark
  ? "radial-gradient(90% 120% at 12% 0%, #1c3a41, transparent), radial-gradient(80% 100% at 95% 30%, #2b2740, transparent), #101b1e"
  : "radial-gradient(90% 120% at 12% 0%, #dcebee, transparent), radial-gradient(80% 100% at 95% 30%, #efe6dc, transparent), #dfe8e6";

setTimeout(() => {
  if (scene === "recording") {
    record();
    setTimeout(finish, 6000);
  } else if (scene === "failed") {
    stage("failed", "The microphone sends no sound at all. Check its mute key, or choose another one in Settings.");
  } else if (scene === "meeting") {
    let seconds = 754;
    setInterval(() => {
      seconds += 0.1;
      emit("meeting-level", { microphone: loudness(seconds), system: loudness(seconds + 0.7), seconds });
    }, 100);
  }
}, 200);
