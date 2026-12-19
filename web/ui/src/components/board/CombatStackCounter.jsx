import useUiText from "@/i18n/useUiText";
import "./combat-stack-counter.css";

const stop = (event) => {
  event.stopPropagation();
};

const accentVars = (accent) => (accent ? { "--stack-accent": accent.hex, "--stack-accent-rgb": accent.rgb } : undefined);

/**
 * Stepper under a pile of interchangeable attackers or blockers.
 *
 * X/Y reads "X of this pile's Y copies go to the selected target". With more
 * than one legal target (several defending players, planeswalkers, or several
 * attackers to block) a row of swatches in each target's player colour picks
 * which target the stepper edits; each swatch shows its count, and a
 * segmented bar shows how the whole pile is split. Non-player targets are
 * diamonds, so a planeswalker never reads as its controller.
 */
export default function CombatStackCounter({
  mode,
  targets,
  activeKey,
  total,
  onSelectTarget,
  onAdjust,
}) {
  const ui = useUiText();
  const active = targets.find((target) => target.key === activeKey) || targets[0];
  if (!active) return null;
  const assigned = targets.reduce((sum, target) => sum + target.count, 0);
  const blocking = mode === "blockers";
  const multiTarget = targets.length > 1;
  const segments = [];
  for (const target of targets) {
    for (let index = 0; index < target.count; index += 1) segments.push(target);
  }
  while (segments.length < total) segments.push(null);

  return (
    <div
      className="combat-stack-counter"
      data-mode={mode}
      data-multi-target={multiTarget ? "true" : "false"}
      data-combat-stack-counter="true"
      style={accentVars(active.accent)}
      onPointerDown={stop}
      onPointerUp={stop}
      onClick={stop}
    >
      {multiTarget && (
        <div className="combat-stack-counter__targets" role="radiogroup" aria-label={ui(mode === "blockers" ? "Attacker to block" : "Attack target")}>
          {targets.map((target) => (
            <button
              key={target.key}
              type="button"
              role="radio"
              aria-checked={target.key === active.key}
              aria-label={ui("{0}: {1} of {2}", { 0: target.label, 1: target.count, 2: total })}
              title={ui("{0}: {1} of {2}", { 0: target.label, 1: target.count, 2: total })}
              className="combat-stack-counter__target"
              data-active={target.key === active.key ? "true" : "false"}
              data-kind={target.kind || "player"}
              data-count={target.count > 0 ? target.count : undefined}
              style={accentVars(target.accent)}
              onClick={() => onSelectTarget(target.key)}
            >
              {target.count > 0 ? target.count : ""}
            </button>
          ))}
        </div>
      )}
      <div className="combat-stack-counter__stepper">
        <button
          type="button"
          className="combat-stack-counter__step"
          aria-label={ui(blocking ? "One fewer blocking {0}" : "One fewer attacking {0}", { 0: active.label })}
          disabled={active.count <= active.minimum}
          onClick={() => onAdjust(active.key, -1)}
        >
          −
        </button>
        <span
          className="combat-stack-counter__value"
          aria-live="polite"
          title={ui(blocking ? "{0} of {1} blocking {2}" : "{0} of {1} attacking {2}", { 0: active.count, 1: total, 2: active.label })}
        >
          <b>{active.count}</b>/{total}
        </span>
        <button
          type="button"
          className="combat-stack-counter__step"
          aria-label={ui(blocking ? "One more blocking {0}" : "One more attacking {0}", { 0: active.label })}
          disabled={assigned >= total}
          onClick={() => onAdjust(active.key, 1)}
        >
          +
        </button>
        {multiTarget && (
          <span className="combat-stack-counter__split" aria-hidden="true">
            {segments.map((target, index) => (
              <span
                key={index}
                className="combat-stack-counter__segment"
                data-filled={target ? "true" : "false"}
                style={accentVars(target?.accent)}
              />
            ))}
          </span>
        )}
      </div>
    </div>
  );
}
