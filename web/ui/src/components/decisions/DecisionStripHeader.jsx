import { useGame } from "@/context/GameContext";
import { useI18n } from "@/i18n/I18nContext";
import { currentPriorityPhaseLabel } from "@/lib/constants";

/**
 * The left end of a desktop strip prompt. The card asking for the decision is
 * the heading; without one the decision's own title is. The strip covers the
 * phase track, so the small print beside the heading names the current phase,
 * and nothing else: the text below says what to do. `text` is a resolving
 * card's whole text, which takes the summary's place.
 */
export default function DecisionStripHeader({ title, source = null, summary = null, summaryTitle, text = null, children }) {
  const { state } = useGame();
  const { t } = useI18n();
  return (
    <header className="desktop-decision-window__header">
      <div className="desktop-decision-window__titlebar">
        <div className="desktop-decision-window__heading">
          {source ? <span className="action-strip-decision-source">{source}</span>
            : <span className="action-strip-decision-title">{title}</span>}
        </div>
        <div className="desktop-decision-window__kicker">
          <span className="desktop-decision-window__phase">{currentPriorityPhaseLabel(state?.phase, state?.step, t)}</span>
        </div>
      </div>
      {text}
      {summary && (
        <div className="action-strip-decision-inline-summary" aria-live="polite" title={summaryTitle}>{summary}</div>
      )}
      {children}
    </header>
  );
}
