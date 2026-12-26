import { useGame } from "@/context/GameContext";
import usePrioritySettings from "@/hooks/usePrioritySettings";
import { useI18n } from "@/i18n/I18nContext";
import useUiText from "@/i18n/useUiText";
import { canShowPhasePass } from "@/lib/opening-hand-actions";

export default function NextTurnButton({ className = "decision-phase-pass" }) {
  const { state, startPriorityYield, priorityPolicy } = useGame();
  const status = usePrioritySettings();
  const { t } = useI18n();
  const ui = useUiText();
  const yielding = status.yield?.mode === "next_turn";
  if (state?.active_player == null || state.perspective == null
    || Number(state.active_player) === Number(state.perspective)
    || (!yielding && (!canShowPhasePass(state) || state.stack_objects?.length || status.fullControl || state.loop_shortcut))) return null;

  return <button type="button" className={className} aria-pressed={yielding}
    title={yielding ? ui("Hold Priority") : ui("Pass until the turn ends or something enters the stack")}
    onClick={() => yielding ? priorityPolicy.cancelNextTurn(state) : startPriorityYield("next_turn")}>
    {yielding ? ui("Hold Priority") : t("game.advance.nextTurn")}
  </button>;
}
