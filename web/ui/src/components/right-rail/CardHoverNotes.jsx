import { ComicTooltipBody } from "@/components/ui/comic-tooltip";
import useUiText from "@/i18n/useUiText";
import { getMtgKeywordHelp } from "@/lib/mtg-keywords";
import { counterDisplayLabel } from "@/lib/mana-assets";
import { SymbolText } from "@/lib/mana-symbols";
import "./card-hover-notes.css";

export default function CardHoverNotes({ position, card, battlefield, combat, counters, keywords, locale }) {
  const ui = useUiText();
  if (!position || card.face_down || card.is_face_down) return null;
  const notes = new Map();
  function status(title, description) {
    notes.set(title, { title: ui(title), description: ui(description) });
  }
  if (battlefield) {
    for (const { kind } of counters) {
      const key = kind.toLowerCase();
      if (key === "stun") status("Stun counter", "If this permanent would untap, remove a stun counter instead.");
      if (key === "shield") status("Shield counter", "Remove a shield counter to prevent damage or destruction by an effect. This happens automatically.");
      if (counterDisplayLabel(kind)) status("Power and toughness counters", "Each counter changes power and toughness by the amounts shown.");
    }
    if (card.phased_out) status("Phased out", "Treat this permanent as though it doesn't exist until it phases in.");
    if (card.tapped) status("Tapped", "Can't block or tap to pay a cost.");
    if (card.summoning_sick && !keywords.some(part => part.rule.title === "Haste")) {
      status("Summoning sickness", "Without haste, it can't attack or use {T} or {Q} abilities until its controller's next turn.");
    }
    if (card.damage > 0) status("Damage marked", "Damage stays on a creature until cleanup. Lethal damage can destroy it.");
    if (combat?.attackers?.some(entry => String(entry.creature) === String(card.id))) {
      status("Attacking", "This creature is in combat as an attacker. Blockers can intercept it.");
    }
    if (combat?.blockers?.some(entry => String(entry.blocker) === String(card.id))) {
      status("Blocking", "This creature is intercepting an attacker in combat.");
    }
  }

  for (const part of keywords) {
    const help = getMtgKeywordHelp(part.text, part.rule, locale, part.context);
    if (help.description) notes.set(part.rule.id, help);
  }
  if (!notes.size) return null;
  return (
    <div className="card-hover-notes" style={position}>
      {[...notes].map(([key, note]) => (
        <section key={key} className="comic-tooltip-panel px-3 py-2">
          <ComicTooltipBody title={note.title} description={<SymbolText text={note.description} keywordHelpers={false} />} />
        </section>
      ))}
    </div>
  );
}
