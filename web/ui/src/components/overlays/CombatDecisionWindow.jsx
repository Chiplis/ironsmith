import { createPortal } from "react-dom";
import { useMemo } from "react";
import { useGame } from "@/context/GameContext";
import { useCombatArrowControls } from "@/context/useCombatArrows";
import { useI18n } from "@/i18n/I18nContext";
import useUiText from "@/i18n/useUiText";
import { buildObjectNameById } from "@/lib/decision-object-meta";
import { playerDisplayName, samePlayerId } from "@/lib/player-display";

// Attack and block declarations, grouped: three Grizzly Bears attacking Bob
// read as one "Grizzly Bears ×3 → Bob" cell.
function declarationRows(combatMode, state, nameById) {
  const players = state?.players || [];
  const nameOf = (id) => nameById.get(String(id)) || nameById.get(Number(id)) || `#${id}`;
  const rows = new Map();
  for (const declaration of combatMode?.declarations || []) {
    let from;
    let to;
    if (combatMode.mode === "attackers") {
      from = nameOf(declaration.creature);
      const target = declaration.target || {};
      to = target.player != null ? playerDisplayName(players, target.player)
        : nameOf(target.object ?? target.id ?? target.permanent);
    } else {
      from = nameOf(declaration.blocker);
      to = nameOf(declaration.blocking ?? declaration.attacker);
    }
    const key = `${from}\u0000${to}`;
    const row = rows.get(key) || { key, from, to, count: 0 };
    row.count += 1;
    rows.set(key, row);
  }
  return [...rows.values()];
}

/**
 * The combat prompt on the desktop strip: what to do, and what is declared
 * so far. Attackers and blockers are chosen on the battlefield itself, so the
 * window only reports; its main button stays in the dock.
 */
export default function CombatDecisionWindow({ decision, canAct, host }) {
  const { t } = useI18n();
  const ui = useUiText();
  const { state } = useGame();
  const { combatMode } = useCombatArrowControls();
  const nameById = useMemo(() => {
    const map = buildObjectNameById(state);
    return map instanceof Map ? map : new Map(Object.entries(map || {}));
  }, [state]);
  const attacking = decision.kind === "attackers";
  const rows = combatMode?.mode === decision.kind ? declarationRows(combatMode, state, nameById) : [];
  const waiting = !canAct || !samePlayerId(state?.perspective, decision.player);
  if (!host) return null;
  return createPortal(
    <section className="desktop-decision-window" data-decision-kind={decision.kind}
      aria-label={t(attacking ? "decision.chooseAttackers" : "decision.chooseBlockers")}>
      <header className="desktop-decision-window__header">
        <div className="action-strip-decision-meta flex min-w-0 flex-1">
          <div className="flex min-w-0 items-baseline gap-2">
            <span className="decision-stage-chip">{ui(attacking ? "Attack" : "Block")}</span>
            <div className="action-strip-decision-title text-[11px] font-bold uppercase tracking-[0.14em]">
              {t(attacking ? "decision.chooseAttackers" : "decision.chooseBlockers")}
            </div>
            <div className="action-strip-decision-inline-summary truncate text-[11px]">
              {t(waiting ? "decision.waitingForOpponent" : attacking ? "decision.attackersHint" : "decision.blockersHint")}
            </div>
          </div>
        </div>
      </header>
      <div className="desktop-decision-window__body">
        {rows.length ? (
          <ul className="combat-declaration-list">
            {rows.map((row) => <li key={row.key} className="combat-declaration">
              <span className="combat-declaration__from">{row.from}</span>
              {row.count > 1 && <span className="combat-declaration__count">×{row.count}</span>}
              <span className="combat-declaration__arrow" aria-hidden="true">→</span>
              <span className="combat-declaration__to">{row.to}</span>
            </li>)}
          </ul>
        ) : (
          <p className="combat-declaration-empty">{ui(attacking ? "No attackers declared yet." : "No blockers declared yet.")}</p>
        )}
      </div>
    </section>,
    host,
  );
}
