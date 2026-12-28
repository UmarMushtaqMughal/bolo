// Connection to the program. In a plain browser, sample data stands in for it,
// so the interface can be worked on without building anything.

const tauri = window.__TAURI__;
const preview = tauri ? null : await import("./preview.js");

export const isPreview = !tauri;

export function call(command, parameters = {}) {
  return tauri ? tauri.core.invoke(command, parameters) : preview.call(command, parameters);
}

/** Where the recording of a meeting can be heard. */
export function recordingAddress(id) {
  return tauri ? tauri.core.convertFileSrc(String(id), "recording") : preview.recordingAddress(id);
}

export function on(event, handler) {
  if (tauri) {
    return tauri.event.listen(event, ({ payload }) => handler(payload));
  }
  return preview.on(event, handler);
}
