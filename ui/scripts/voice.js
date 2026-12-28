/** Loudness that rises and falls like speech, for pictures of a dictation where
    nobody speaks. `seconds` is the time since it began. */
export const loudness = (seconds) =>
  Math.min(1, Math.max(0.05, 0.55 + 0.35 * Math.sin(seconds * 5.1) + 0.25 * Math.sin(seconds * 13.7)));
