// The notes of a meeting are Markdown. For the screen they are taken apart into
// a summary, decisions, tasks and questions.

const TASK = /^(\s*[-*] \[)([ xX])(\] )(.*)$/;
const NOTHING = /^none recorded\.?$/i;
/** The headings of MEETING_NOTES_PROMPT in modes.rs. */
const KNOWN = ["summary", "decisions", "action items", "open questions"];

/** Every task, with the number of its line in the notes. */
export function tasksOf(notes) {
  return notes.split("\n").flatMap((text, line) => {
    const found = text.match(TASK);
    if (!found || NOTHING.test(found[4].trim())) {
      return [];
    }
    const named = found[4].match(/^\*\*(.+?):?\*\*:?\s*(.*)$/);
    const [owner, what] = named ? [named[1], named[2]] : ["", found[4]];
    const dated = what.match(/^(.*\S)\s*\(([^()]+)\)\.?$/);
    return [{ line, done: found[2] !== " ", owner, text: dated ? dated[1] : what, due: dated ? dated[2] : "" }];
  });
}

/** The notes with one task ticked or not. */
export function withTask(notes, line, done) {
  const lines = notes.split("\n");
  lines[line] = lines[line].replace(TASK, `$1${done ? "x" : " "}$3$4`);
  return lines.join("\n");
}

/** The parts of notes with the usual headings, or `null` for notes that somebody
    has given a form of their own. */
export function partsOf(notes) {
  const parts = { summary: [], decisions: [], "action items": [], "open questions": [], warnings: [] };
  let section = null;
  for (const raw of notes.split("\n")) {
    const text = raw.trim();
    const heading = text.match(/^#+\s*(.+?):?$/);
    if (heading) {
      section = heading[1].toLowerCase();
      if (!KNOWN.includes(section)) {
        return null;
      }
    } else if (text.startsWith(">")) {
      parts.warnings.push(text.slice(1).trim());
    } else if (text && !section) {
      return null;
    } else if (text) {
      const item = text.replace(/^[-*]\s+/, "");
      if (!NOTHING.test(item.replace(/^\[[ xX]\]\s*/, ""))) {
        parts[section].push(item);
      }
    }
  }
  return section ? parts : null;
}
