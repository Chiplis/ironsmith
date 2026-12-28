import { useGame } from "@/context/GameContext";
import { useI18n } from "@/i18n/I18nContext";
import { currentPriorityPhaseLabel } from "@/lib/constants";

/**
 * The left end of a desktop strip prompt. The card asking for the decision is
 * the heading; without one the decision's own title is. The strip covers the
 * phase track, so the small line above the heading names the current phase.
 * Beside a card, a title such as "Choice 1 of 2" stands in for the stage.
 */
export default function DecisionStripHeader({ stage, title, source = null, summary = null, summaryTitle, children }) {
  const { state } = useGame();
  const { t } = useI18n();
  const titleElement = title && <span className="action-strip-decision-title">{title}</span>;
  return (
    <header className="desktop-decision-window__header">
      <div className="desktop-decision-window__kicker">
        {!(source && title) && stage && <span className="decision-stage-chip">{stage}</span>}
        {source && titleElement}
        <span className="desktop-decision-window__phase">{currentPriorityPhaseLabel(state?.phase, state?.step, t)}</span>
      </div>
      <div className="desktop-decision-window__heading">
        {source ? <span className="action-strip-decision-source">{source}</span> : titleElement}
      </div>
      {summary && (
        <div className="action-strip-decision-inline-summary" aria-live="polite" title={summaryTitle}>{summary}</div>
      )}
      {children}
    </header>
  );
}
