import { SymbolText } from "@/lib/mana-symbols";
import { useCallback, useEffect, useId, useMemo, useState } from "react";
import useUiText from "@/i18n/useUiText";
import { useGame } from "@/context/GameContext";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { ScrollArea } from "@/components/ui/scroll-area";
import { initialCounterDraft, parseCounterAllocationChoice, updateCounterDraft } from "@/lib/counter-choice";
import DecisionSummary from "./DecisionSummary";

export default function SelectCountersDecision({ decision, canAct, inlineSubmit = true, onSubmitActionChange = null, hideDescription = false, layout = "panel" }) {
  const ui = useUiText();
  const { dispatch } = useGame();
  const inputId = useId();
  const [entries, setEntries] = useState(() => initialCounterDraft(decision));
  // Memoized: a new choice object each render would re-announce Submit to the
  // parent every render, and that parent update re-renders this forever.
  const choice = useMemo(() => parseCounterAllocationChoice(decision, entries), [decision, entries]);
  const single = decision.max_total === "1";
  const showSubmit = !single || decision.min_total === "0";
  const label = single ? ui("Skip") : ui("Submit");
  const canSubmit = Boolean(canAct && choice);
  const submit = useCallback(() => {
    if (canSubmit) dispatch(choice.command, `Removed ${choice.total} counters`);
  }, [canSubmit, choice, dispatch]);
  useEffect(() => {
    if (!showSubmit || !onSubmitActionChange) return undefined;
    onSubmitActionChange({ label, disabled: !canSubmit, onSubmit: submit });
    return () => onSubmitActionChange(null);
  }, [showSubmit, label, onSubmitActionChange, canSubmit, submit]);
  return <div className="flex h-full min-h-0 flex-col gap-2">
    <DecisionSummary decision={decision} hideDescription={hideDescription} layout={layout} />
    {single ? <div className={layout === "strip" ? "decision-strip-options-row" : "flex flex-col gap-1"}>
      {(decision.options || []).map(option => {
        const pick = parseCounterAllocationChoice(decision, [{ index: option.index, value: "1" }]);
        return <div key={option.index} className="decision-target-option">
          <Button variant="ghost" className="decision-option-row" disabled={!canAct || !pick}
            onClick={() => dispatch(pick.command, option.description)}>
            <SymbolText text={option.description} />
          </Button>
        </div>;
      })}
    </div> : <>
    <div id={`${inputId}-range`} className="decision-helper-text">{decision.min_total} – {decision.max_total}</div>
    <ScrollArea className="flex-1 min-h-0">
      <div className={layout === "strip" ? "decision-allocation-rows flex min-w-max gap-3" : "flex flex-col gap-2"}>
        {(decision.options || []).map((option) => <label key={option.index} className={layout === "strip" ? "decision-field-row flex items-center gap-2" : "flex items-center gap-2"}>
          <SymbolText text={option.description} />
          <Input type="text" inputMode="numeric" pattern="[0-9]*" className="decision-inline-input w-32"
            aria-label={option.description} aria-describedby={`${inputId}-range`} aria-invalid={!choice}
            value={entries.find((entry) => entry.index === option.index)?.value ?? "0"}
            disabled={!canAct || option.legal === false}
            onChange={(event) => setEntries((old) => updateCounterDraft(old, option.index, event.target.value))}
            onKeyDown={(event) => { if (event.key === "Enter" && canSubmit) { event.preventDefault(); submit(); } }} />
        </label>)}
      </div>
    </ScrollArea>
    </>}
    {inlineSubmit && showSubmit && <Button variant="ghost" size="sm" className="decision-submit-button" disabled={!canSubmit} onClick={submit}>{label}</Button>}
  </div>;
}
