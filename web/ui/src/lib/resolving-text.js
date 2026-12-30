import { splitPrintedSentences } from "./decision-text-translation.js";

// These either have their own window or are asked before anything resolves.
const OTHER_PROMPTS = new Set(["priority", "targets", "mana_payment", "attackers", "blockers"]);

const plain = (text) => String(text || "").replace(/\s+/g, " ").trim();
const bare = (text) => plain(text).replace(/[.!?]+$/, "").toLowerCase();

// The snapshot joins a spell's printed lines with "; ". A line ends with its
// own punctuation (or a keyword), a semicolon inside a sentence never does.
function printedLines(entry) {
  const text = entry.ability_text || entry.effect_text || "";
  return text.split(/\n|(?<=[.!?)"”—]); /).map(plain).filter(Boolean);
}

/**
 * The whole text of the spell or ability that is asking for a decision, with
 * the sentence(s) the prompt quotes marked `current`. `lead` is the prompt
 * itself when the text does not contain it, or contains it more than once.
 * Null when the decision does not come from the resolving object.
 */
export function resolvingText({ decision, resolving, prompt }) {
  if (!decision || !resolving || OTHER_PROMPTS.has(decision.kind) || decision.source_id == null) return null;
  const sourceId = String(decision.source_id);
  if (![resolving.inspect_object_id, resolving.id].some((id) => id != null && String(id) === sourceId)) return null;
  const lines = printedLines(resolving).map((line) =>
    splitPrintedSentences(line).map((text) => ({ text, current: false })));
  if (lines.length === 0) return null;

  const quote = bare(prompt);
  const matches = [];
  for (const line of quote ? lines : []) {
    const text = line.map((sentence) => sentence.text).join(" ").toLowerCase();
    for (let at = text.indexOf(quote); at >= 0; at = text.indexOf(quote, at + quote.length)) {
      // "a card" must not match inside "a cardboard".
      const inWord = /\w/.test(text[at - 1] || "") || /\w/.test(text[at + quote.length] || "");
      if (!inWord) matches.push({ line, from: at, to: at + quote.length });
    }
  }
  if (matches.length !== 1) return { lead: plain(prompt), lines };
  const [{ line, from, to }] = matches;
  let start = 0;
  for (const sentence of line) {
    const end = start + sentence.text.length;
    sentence.current = start < to && end > from;
    start = end + 1;
  }
  return { lead: "", lines };
}
