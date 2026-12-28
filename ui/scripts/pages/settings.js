import { call } from "../bridge.js";
import { designChoice } from "../designs.js";
import { confirmAction, fill, h, megabytes, row, segmented, toast, toggle, when } from "../dom.js";
import { LANGUAGES } from "../languages.js";
import { shortcutButton } from "../shortcut.js";
import { restartAsAdministrator, saveConfig, state, watch } from "../store.js";

export function render(container) {
  let timer;
  const permissions = h("section", { class: "sheet rows" });
  const network = h("p", { class: "quiet" });
  const version = h("div", {});

  const set = (path) => (value) => {
    const names = path.split(".");
    const last = names.pop();
    return saveConfig((config) => {
      names.reduce((object, name) => object[name], config)[last] = value;
    });
  };
  const quietly = (path) => (value) => set(path)(value).catch(draw);

  function select(label, options, value, onChange) {
    return h(
      "select",
      { "aria-label": label, onChange: (event) => onChange(event.target.value) },
      options.map(([key, text]) => h("option", { value: key, selected: String(key) === String(value) }, text)),
    );
  }

  function draw() {
    const { config } = state;
    fill(
      container,
      h("div", { class: "page-head" }, h("h1", {}, "Settings")),

      h("h2", { class: "group" }, "Dictation"),
      h(
        "section",
        { class: "sheet rows" },
        row("Key", "Works in every app. Click it to choose another one.", shortcutButton("dictate")),
        row(
          "How the key works",
          {
            hold: "Records only while you hold it. A tap does nothing.",
            smart: "Hold it while you speak, or tap it once to talk hands-free and again to finish.",
            toggle: "Press once to start and once more to finish.",
          }[config.hotkeys.behavior],
          segmented(
            "How the key works",
            [
              ["hold", "Hold"],
              ["smart", "Hold or tap"],
              ["toggle", "Press"],
            ],
            config.hotkeys.behavior,
            (value) => set("hotkeys.behavior")(value).then(draw),
          ),
        ),
        row("Next mode", "Switches to the next mode without opening Bolo.", shortcutButton("next_mode")),
        row("Insert again", "Inserts your last dictation once more.", shortcutButton("paste_last")),
        row("Microphone", null, microphoneField(config.audio.microphone)),
        config.hotkeys.behavior !== "hold" &&
          row(
            "Finish after a pause",
            "Hands-free only.",
            select(
              "Finish after a pause",
              [
                [0, "Never"],
                [1500, "1.5 seconds"],
                [2500, "2.5 seconds"],
                [4000, "4 seconds"],
              ],
              config.audio.auto_stop_silence_ms,
              (value) => quietly("audio.auto_stop_silence_ms")(Number(value)),
            ),
          ),
        row("Start and stop sounds", null, toggle("Start and stop sounds", config.audio.sounds, quietly("audio.sounds"))),
      ),

      h("h2", { class: "group" }, "Design"),
      designRows(config.interface),

      h("h2", { class: "group" }, "Speech"),
      h(
        "section",
        { class: "sheet rows" },
        takesLanguage() &&
          row(
            "Language you speak",
            "Naming it is more reliable than letting the model find out.",
            select("Language you speak", LANGUAGES, config.speech.language, quietly("speech.language")),
          ),
        row(
          "Speed or accuracy",
          config.speech.window_seconds >= 30
            ? "Listens to longer pieces at a time. Better with background noise, but about twice the wait."
            : "Quick, and just as accurate when it is reasonably quiet around you.",
          segmented(
            "Speed or accuracy",
            [
              [15, "Fast"],
              [30, "Noisy room"],
            ],
            config.speech.window_seconds >= 30 ? 30 : 15,
            (value) => set("speech.window_seconds")(value).then(draw),
          ),
        ),
        row(
          "Work ahead during pauses",
          "Starts writing whenever you hesitate, so the text is ready sooner. Uses more power.",
          toggle("Work ahead during pauses", config.speech.transcribe_during_pauses, quietly("speech.transcribe_during_pauses")),
        ),
        row(
          "Run speech on",
          state.speech.notice ?? (state.speech.device ? `Now on ${state.speech.device}.` : null),
          select("Run speech on", DEVICES, config.speech.device, (value) => set("speech.device")(value).then(draw)),
        ),
        config.speech.device !== "cpu" &&
          row(
            "Go first on the graphics card",
            "Dictation does not wait for other programs that keep the card busy. A card that also draws your screen is left alone.",
            toggle("Go first on the graphics card", config.speech.go_first, quietly("speech.go_first")),
          ),
        row(
          "Free memory when idle",
          "The next dictation then takes a few seconds longer.",
          select("Free speech memory when idle", IDLE, config.speech.unload_after_minutes, (value) =>
            quietly("speech.unload_after_minutes")(Number(value)),
          ),
        ),
      ),

      h("h2", { class: "group" }, "Rewriting"),
      languageRows(config.llm),

      h("h2", { class: "group" }, "Inserting text"),
      h(
        "section",
        { class: "sheet rows" },
        row(
          "Method",
          {
            paste: "Fastest. Your clipboard is put back afterwards.",
            type: "Sends key presses. Slower, but never touches the clipboard.",
            copy_only: "Only copies the text. You paste it yourself.",
          }[config.output.method],
          segmented(
            "Method",
            [
              ["paste", "Paste"],
              ["type", "Type"],
              ["copy_only", "Copy only"],
            ],
            config.output.method,
            (value) => set("output.method")(value).then(draw),
          ),
        ),
        row(
          "Put the clipboard back",
          "Dictated text is also kept out of the Windows clipboard history.",
          toggle("Put the clipboard back", config.output.restore_clipboard, quietly("output.restore_clipboard")),
        ),
        row(
          "Add a space at the end",
          "So the next dictation does not stick to this one.",
          toggle("Add a space at the end", config.output.trailing_space, quietly("output.trailing_space")),
        ),
      ),

      h("h2", { class: "group" }, "Privacy"),
      h(
        "section",
        { class: "sheet rows" },
        row("Connections right now", network, null),
        row(
          "Allow local network",
          "Lets you use a language model on another computer at home or at work. The internet stays blocked.",
          toggle("Allow local network", config.network.allow_lan, (value) => set("network.allow_lan")(value).then(draw).catch(draw)),
        ),
        row("Keep a history", "Stored only on this computer.", toggle("Keep a history", config.history.enabled, quietly("history.enabled"))),
        row(
          "Delete old dictations",
          "Files and meetings are kept.",
          select(
            "Delete old dictations",
            [
              [0, "Never"],
              [1, "After a day"],
              [7, "After a week"],
              [30, "After a month"],
              [365, "After a year"],
            ],
            config.history.keep_days,
            (value) => quietly("history.keep_days")(Number(value)),
          ),
        ),
        row(
          "Keep the audio of dictations",
          null,
          toggle("Keep the audio of dictations", config.history.keep_audio, quietly("history.keep_audio")),
        ),
        row(
          "Delete everything",
          "Removes all dictations, transcripts and notes from the history.",
          h(
            "button",
            {
              type: "button",
              class: "button danger",
              onClick: async () => {
                if (await confirmAction("Delete the whole history? This cannot be undone.", "Delete everything")) {
                  await call("clear_history");
                  state.last = null;
                  toast("History deleted");
                }
              },
            },
            "Delete history",
          ),
        ),
      ),

      h("h2", { class: "group" }, "Permissions"),
      permissions,

      h("h2", { class: "group" }, "Starting and closing"),
      h(
        "section",
        { class: "sheet rows" },
        row(
          "Start with Windows",
          "Bolo then waits next to the clock, without a window.",
          toggle("Start with Windows", config.interface.start_with_system, quietly("interface.start_with_system")),
        ),
        row(
          "Open this window at the start",
          "When you start Bolo yourself. The key works without the window too.",
          toggle("Open this window at the start", !config.interface.start_hidden, (value) => quietly("interface.start_hidden")(!value)),
        ),
        row(
          "Closing this window",
          "Bolo keeps working next to the clock. To end it, right-click its icon there and choose Quit Bolo.",
          h("button", { type: "button", class: "button", onClick: () => call("window_action", { action: "quit" }) }, "Quit Bolo"),
        ),
      ),

      h("h2", { class: "group" }, "Updates"),
      h(
        "section",
        { class: "sheet rows" },
        state.update.supported &&
          row(
            "Look for new versions",
            "Once a day Bolo asks GitHub, gets a new version ready and shows you what is new. Nothing is installed unless you say so.",
            toggle("Look for new versions", config.updates.automatic, quietly("updates.automatic")),
          ),
        version,
      ),

      h(
        "p",
        { class: "quiet foot" },
        h("button", { type: "button", class: "link", onClick: () => call("open_data_folder") }, "Open the data folder"),
      ),
    );
    drawVersion();
  }

  function designRows(look) {
    const words = row(
      "Show words while speaking",
      "Below the orb.",
      toggle("Show words while speaking", look.live_preview, quietly("interface.live_preview")),
    );
    words.hidden = look.overlay_design !== "orb";
    const choose = async (design) => {
      words.hidden = design !== "orb";
      try {
        await set("interface.overlay_design")(design);
        // So that it is seen where it will be.
        await call("demonstrate_overlay");
      } catch {
        draw();
      }
    };
    return h(
      "section",
      { class: "sheet rows" },
      h(
        "div",
        { class: "row designs-row" },
        h(
          "div",
          { class: "row-text" },
          h("h3", {}, "What you see while you speak"),
          h("p", {}, "Choose one and it shows itself on your screen for a moment. Esc sends it away at any time, whatever it is showing."),
        ),
        designChoice(look.overlay_design, choose),
      ),
      row(
        "Where it appears",
        null,
        segmented(
          "Where it appears",
          [
            ["top", "Below the camera"],
            ["bottom", "Bottom"],
          ],
          look.overlay,
          (edge) =>
            set("interface.overlay")(edge)
              .then(() => call("demonstrate_overlay"))
              .catch(draw),
        ),
      ),
      words,
      row(
        "Theme",
        "The colours of this window.",
        segmented(
          "Theme",
          [
            ["system", "System"],
            ["light", "Light"],
            ["dark", "Dark"],
          ],
          look.theme,
          quietly("interface.theme"),
        ),
      ),
      row(
        "Glass",
        "Lets your wallpaper shine through this window, and the colours of your screen through the mini.",
        toggle("Glass", look.glass, quietly("interface.glass")),
      ),
    );
  }

  /** The speech model in use can be told which of many languages is spoken. */
  function takesLanguage() {
    const { model } = state.config.speech;
    const spec = state.models.find((candidate) => (model ? candidate.id === model : candidate.name === state.speech.model));
    // Nothing is known about a model file of the user's own.
    return spec ? spec.takes_language : Boolean(model);
  }

  function drawVersion() {
    const { state: step, release, looked_ms: looked, share, message, supported } = state.update;
    const busy = ["looking", "fetching", "installing"].includes(step);
    const text = {
      idle: looked > 0 ? `Last looked: ${when(looked)}.` : "Bolo has not looked for a newer one yet.",
      looking: "Asking GitHub…",
      newest: `This is the newest version. Last looked: ${when(looked)}.`,
      fetching: release && `Downloading version ${release.version}, ${Math.round((share ?? 0) * 100)}\u00a0% of ${megabytes(release.bytes)}.`,
      ready: release && `Version ${release.version} is ready to be installed.`,
      installing: "Installing. Bolo closes and comes back by itself.",
      failed: message,
    }[step];
    fill(
      version,
      row(
        `Bolo ${state.version}`,
        supported ? text : "New versions are on github.com/therajpoots/bolo.",
        supported &&
          h(
            "button",
            {
              type: "button",
              class: "button",
              disabled: busy,
              onClick: () => call(step === "ready" ? "show_update" : "look_for_update"),
            },
            step === "ready" ? "See what is new" : "Look now",
          ),
      ),
    );
  }

  const DEVICES = [
    ["auto", "Whatever is fastest"],
    ["gpu", "Graphics card"],
    ["cpu", "Processor"],
  ];
  const IDLE = [
    [0, "Never"],
    [5, "After 5 minutes"],
    [20, "After 20 minutes"],
    [60, "After an hour"],
  ];

  function microphoneField(current) {
    const field = select("Microphone", [["", "System default"]], current ?? "", (value) => quietly("audio.microphone")(value || null));
    call("microphones")
      .then((microphones) => {
        field.append(
          ...microphones.map((microphone) =>
            h("option", { value: microphone.id, selected: microphone.id === current }, microphone.name),
          ),
        );
      })
      .catch((problem) => toast(String(problem), "problem"));
    return field;
  }

  function languageRows(llm) {
    const { language } = state;
    const status =
      language.message ??
      { ready: `Ready: ${language.model} on ${language.device}.`, starting: "Loading…", stopped: "Loads when you dictate." }[language.state];
    const url = (path, value) =>
      h("input", {
        type: "url",
        value,
        "aria-label": "Address",
        spellcheck: false,
        onChange: (event) => set(path)(event.target.value.trim()).then(draw).catch(draw),
      });
    const ollama = h("select", { "aria-label": "Ollama model", onChange: (event) => set("llm.ollama_model")(event.target.value).then(draw) });
    if (llm.provider === "ollama") {
      ollama.append(h("option", { value: llm.ollama_model }, llm.ollama_model || "Choose a model"));
      call("ollama_models", { url: llm.ollama_url })
        .then((models) =>
          ollama.append(...models.filter((name) => name !== llm.ollama_model).map((name) => h("option", { value: name }, name))),
        )
        .catch(() => {});
    }
    return h(
      "section",
      { class: "sheet rows" },
      row(
        "Language model",
        status,
        select(
          "Language model",
          [
            ["built_in", "Built in"],
            ["ollama", "Ollama"],
            ["llama_cpp", "llama.cpp server"],
            ["off", "Off"],
          ],
          llm.provider,
          (value) => set("llm.provider")(value).then(draw),
        ),
      ),
      llm.provider === "ollama" && row("Ollama address", null, url("llm.ollama_url", llm.ollama_url)),
      llm.provider === "ollama" && row("Ollama model", null, ollama),
      llm.provider === "llama_cpp" && row("Server address", null, url("llm.llama_cpp_url", llm.llama_cpp_url)),
      llm.provider !== "off" &&
        row(
          "Check every rewrite",
          "Compares the result with what you said. If words, numbers or addresses were made up, your exact words are used.",
          toggle("Check every rewrite", llm.strict, quietly("llm.strict")),
        ),
      llm.provider !== "off" &&
        row(
          "Give up after",
          "Then your exact words are inserted.",
          select(
            "Give up after",
            [
              [4000, "4 seconds"],
              [8000, "8 seconds"],
              [12000, "12 seconds"],
              [30000, "30 seconds"],
            ],
            llm.timeout_ms,
            (value) => quietly("llm.timeout_ms")(Number(value)),
          ),
        ),
      llm.provider === "built_in" &&
        row("Run it on", null, select("Run the language model on", DEVICES, llm.device, (value) => set("llm.device")(value).then(draw))),
      llm.provider === "built_in" &&
        row(
          "Free memory when idle",
          null,
          select("Free language memory when idle", IDLE, llm.unload_after_minutes, (value) =>
            quietly("llm.unload_after_minutes")(Number(value)),
          ),
        ),
    );
  }

  async function drawPermissions() {
    state.permissions = await call("permissions");
    fill(
      permissions,
      ...state.permissions.map((permission) =>
        row(
          h("span", { class: `lamp ${{ granted: "good", denied: "bad", unknown: "idle" }[permission.state]}` }, permission.name),
          permission.explanation,
          permission.action &&
            h(
              "button",
              {
                type: "button",
                class: "button",
                onClick: () =>
                  permission.id === "insert" ? restartAsAdministrator() : call("open_permission", { id: permission.id }),
              },
              permission.action,
            ),
        ),
      ),
    );
  }

  async function drawNetwork() {
    const report = await call("network_report");
    const outside = [...new Set(report.outside)].join(", ");
    if (!report.known) {
      network.textContent = "This system does not tell which program owns a connection.";
    } else if (report.errands.length > 0) {
      const reasons = { models: "downloading what you asked for", update: "looking for a new version on GitHub" };
      network.textContent = `Open for ${report.errands.map((errand) => reasons[errand]).join(" and ")}${outside && `: ${outside}`}.`;
    } else if (!outside) {
      network.textContent = `None leave this computer${report.enforced ? ", and Windows stops any that would try" : ""}. Bolo and its helpers are ${report.processes} processes with ${report.local} connections among themselves.`;
    } else if (report.enforced) {
      network.textContent = `Windows is stopping an attempt to reach ${outside}.`;
    } else {
      network.textContent = `To another computer: ${outside}`;
    }
  }

  draw();
  drawPermissions();
  drawNetwork();
  timer = setInterval(() => {
    drawNetwork();
    drawPermissions();
  }, 5000);
  const stops = [
    watch("status", () => {
      // Redrawing would interrupt someone who is choosing or typing.
      if (!container.contains(document.activeElement) || document.activeElement === container) {
        draw();
      }
    }),
    watch("update", drawVersion),
  ];
  return () => {
    clearInterval(timer);
    stops.forEach((stop) => stop());
  };
}
