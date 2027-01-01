import { stripInspectorAbilityPrefixes } from "./inspector-ability-lines.js";
import { KEYWORD_COLORS } from "./effect-palette.js";
import { isKeywordAction, splitTextWithMtgKeywordRules } from "./mtg-keywords.js";

export function hoverKeywords(card, battlefield, rules, counters = [], locale = "en", mechanics = []) {
  // Unchanged permanents omit ability labels. Inspector compiled_text is
  // authoritative even when empty (all abilities removed).
  const current = battlefield && (Array.isArray(card.compiled_text) ? card.compiled_text
    : card.abilities?.length ? card.abilities : null);
  const lines = current || [rules, ...(card.keywords || [])];
  const keywords = new Map();
  function add(line) {
    // Only walk a list that starts with a declaration. A trigger such as
    // "When this enters, target creature gains flying, haste" declares neither.
    for (const clause of line.replace(/\([^()]*\)/g, "").split(",")) {
      const [part] = splitTextWithMtgKeywordRules(clause.trim(), locale, mechanics);
      if (part?.type !== "keyword" || isKeywordAction(part.rule)) break;
      const suffix = part.context.trim().replace(/\.$/, "");
      if (suffix && Object.hasOwn(KEYWORD_COLORS, part.text.toLowerCase())
        && !/^(ward|protection|hexproof|trample)$/i.test(part.text)) break;
      if (!keywords.has(part.rule.id)) keywords.set(part.rule.id, part);
      if (suffix) break;
    }
  }
  for (const entry of lines) {
    for (const line of stripInspectorAbilityPrefixes(entry || "").split("\n")) add(line);
  }
  if (battlefield && !current) {
    for (const { kind } of counters) {
      if (Object.hasOwn(KEYWORD_COLORS, kind.toLowerCase())) add(kind);
    }
  }
  return [...keywords.values()];
}
