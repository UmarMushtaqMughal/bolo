import { h } from "./dom.js";

const PIECES = /(\*\*[^*]+\*\*|\*[^*\s][^*]*\*|`[^`]+`|\[[^\]]+\]\([^)]+\))/;

/** Bold, italic, code, and links as their text. Nothing here can become HTML. */
export function inline(text) {
  return text.split(PIECES).map((piece, index) => {
    if (index % 2 === 0) {
      return piece;
    }
    if (piece.startsWith("**")) {
      return h("strong", {}, piece.slice(2, -2));
    }
    if (piece.startsWith("*")) {
      return h("em", {}, piece.slice(1, -1));
    }
    if (piece.startsWith("`")) {
      return h("code", {}, piece.slice(1, -1));
    }
    return piece.slice(1, piece.indexOf("]"));
  });
}

/** Just enough Markdown for meeting notes and release notes: headings, lists,
    tasks and quotes. */
export function markdown(source) {
  const blocks = [];
  let list = null;
  for (const raw of source.split("\n")) {
    const text = raw.trim();
    const item = text.match(/^[-*] (?:\[([ xX])\] )?(.*)$/);
    if (item) {
      if (!list) {
        list = h("ul", {});
        blocks.push(list);
      }
      list.append(h("li", { class: item[1] === undefined ? "" : "task", dir: "auto" }, inline(item[2])));
      continue;
    }
    list = null;
    if (text.startsWith("#")) {
      blocks.push(h("h3", {}, text.replace(/^#+\s*/, "")));
    } else if (text.startsWith(">")) {
      blocks.push(h("p", { class: "notice" }, inline(text.slice(1).trim())));
    } else if (text) {
      blocks.push(h("p", { dir: "auto" }, inline(text)));
    }
  }
  return h("div", { class: "markdown" }, blocks);
}
