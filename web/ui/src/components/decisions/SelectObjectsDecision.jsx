import ChoiceWithSubmit from "./ChoiceWithSubmit";
import { battlefieldPileFor, pileChoice } from "@/lib/battlefield-piles";
import { groupDecisionCards, nextGroupedCardChoice } from '@/lib/decision-card-groups';
import DecisionObjectLabel from "./DecisionObjectLabel";
import { isObjectSelectionValid } from "@/lib/object-selection-validation";
import useUiText from "@/i18n/useUiText";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useGame } from "@/context/GameContext";
import { useHover } from "@/context/HoverContext";
import { Button } from "@/components/ui/button";
import { useI18n } from "@/i18n/I18nContext";
import { useTranslatedCardNames } from "@/i18n/useTranslatedCardName";
import { cn } from "@/lib/utils";
import DecisionSummary from "./DecisionSummary";
import HighlightedDecisionText from "./HighlightedDecisionText";
import { decisionOptionAccentVars, getPlayerAccent } from "@/lib/player-colors";
import { buildObjectControllerById } from "@/lib/decision-object-meta";
import {
  SELECT_OBJECT_CHOICE_EVENT,
  isObjectChosen,
} from "@/lib/object-selection";
import {
  useChosenObjectIds,
  useObjectSelectionActions,
} from "@/context/ObjectSelectionContext";

const STRIP_ITEM_BASE_CLASS = "decision-option-row decision-option-row--strip decision-option-row--vertical-object-select h-auto min-h-9 w-full min-w-0 justify-start self-stretch px-2.5 py-1.5 text-left text-[12px] font-semibold whitespace-normal";
const STRIP_ITEM_ACTIVE_CLASS = "is-selected";
const STRIP_ITEM_DISABLED_CLASS = "is-disabled";

export default function SelectObjectsDecision({
  decision,
  canAct,
  inspectorOracleTextHeight = 0,
  inlineSubmit = true,
  onSubmitActionChange = null,
  hideDescription = false,
  layout = "panel",
}) {
  const ui = useUiText();
  const { dispatch, state, playerAccentOverrides } = useGame();
  const { hoveredObjectId, hoverCard, clearHover, setHoverLinkedObjects, clearHoverLinkedObjects } = useHover();
  useEffect(() => () => clearHoverLinkedObjects(), [clearHoverLinkedObjects]);
  const stripLayout = layout === "strip";
  const candidates = useMemo(() => decision.candidates || [], [decision.candidates]);
  const { t } = useI18n();
  // Candidate rows name cards, so they use the official localized printing.
  const localizeCardName = useTranslatedCardNames(
    useMemo(() => candidates.map((candidate) => candidate?.name), [candidates])
  );
  // Choices live above this panel: every card surface renders a check for them.
  const selected = useChosenObjectIds();
  const { applyChoice, clearChoices } = useObjectSelectionActions() || {};
  const min = decision.min ?? 0;
  const max = decision.max ?? candidates.length;
  const allowPartialCompletion = decision.allow_partial_completion === true;
  const hideTimerRef = useRef(null);
  const optionsMaxHeight = useMemo(() => {
    const oracleHeight = Number(inspectorOracleTextHeight);
    if (!Number.isFinite(oracleHeight) || oracleHeight <= 0) return 360;
    const dynamicMax = Math.round(420 - (oracleHeight * 0.55));
    return Math.max(180, Math.min(360, dynamicMax));
  }, [inspectorOracleTextHeight]);
  const objectControllerById = useMemo(
    () => buildObjectControllerById(state),
    [state]
  );

  const candidateGroups = useMemo(() => groupDecisionCards(candidates, state, decision), [candidates, state, decision]);
  const scopedCandidates = useMemo(() => {
    if (stripLayout) return candidates;
    if (hoveredObjectId == null) return candidates;
    const hoveredStr = String(hoveredObjectId);
    const hasHoveredCandidate = candidates.some((c) => String(c.id) === hoveredStr);
    if (!hasHoveredCandidate) return candidates;
    return candidateGroups.filter(group => group.members.some(c => String(c.id) === hoveredStr || isObjectChosen(selected, c.id)))
      .flatMap(group => group.members);
  }, [candidates, candidateGroups, hoveredObjectId, selected, stripLayout]);
  const showRows = scopedCandidates.length > 0;
  const [visibleCandidates, setVisibleCandidates] = useState(scopedCandidates);
  const visibleGroups = useMemo(() => groupDecisionCards(visibleCandidates, state, decision), [visibleCandidates, state, decision]);
  const focusedToHover = hoveredObjectId != null
    && candidates.some((c) => String(c.id) === String(hoveredObjectId));
  const showHeader = !stripLayout;

  const chooseObject = useCallback((id, mode = "toggle") => {
    applyChoice?.({ objectId: id, mode, max });
  }, [applyChoice, max]);

  useEffect(() => {
    const onExternalObjectChoice = (event) => {
      if (!canAct) return;
      const externalObjectId = event?.detail?.objectId;
      if (externalObjectId == null) return;
      const mode = event?.detail?.mode || "toggle";
      const legalCandidate = (id) => candidates.find(
        (candidate) => String(candidate?.id) === String(id) && candidate.legal !== false
      );
      let matchedCandidate = legalCandidate(externalObjectId);
      if (!matchedCandidate) return;
      // A field click reaches only a pile's top card: it adds the pile's next
      // copy that is not chosen yet, as long as the selection has room.
      const pile = mode === "add" ? battlefieldPileFor(externalObjectId) : null;
      if (pile && isObjectChosen(selected, matchedCandidate.id)) {
        const choice = pileChoice(pile.ids, {
          eligible: (id) => Boolean(legalCandidate(id)),
          chosen: (id) => isObjectChosen(selected, id),
          canAdd: () => selected.length < max,
        });
        if (choice?.add == null) return;
        matchedCandidate = legalCandidate(choice.add);
      }
      chooseObject(matchedCandidate.id, mode);
    };

    window.addEventListener(SELECT_OBJECT_CHOICE_EVENT, onExternalObjectChoice);
    return () => {
      window.removeEventListener(SELECT_OBJECT_CHOICE_EVENT, onExternalObjectChoice);
    };
  }, [canAct, candidates, chooseObject, max, selected]);

  const canSubmit = isObjectSelectionValid(decision, selected);
  const selectedIds = useMemo(() => Array.from(selected), [selected]);
  const submitRangeLabel = allowPartialCompletion
    ? `0-${max}`
    : (min === max ? min : `${min}-${max}`);
  const optionalSingle = decision.choice_step?.text && min === 0 && max === 1;
  const submitLabel = optionalSingle && canSubmit
    ? t(selected.length === 0 ? "decision.chooseNone" : "decision.submitPlain")
    : t("decision.submit", { progress: `${selected.length}/${submitRangeLabel}` });
  const handleSubmit = useCallback(() => {
    dispatch(
      { type: "select_objects", object_ids: selectedIds },
      `Selected ${selectedIds.length} object(s)`
    );
    clearChoices?.();
  }, [clearChoices, dispatch, selectedIds]);

  useEffect(() => {
    if (!onSubmitActionChange) return undefined;
    onSubmitActionChange({
      label: submitLabel,
      disabled: !canAct || !canSubmit,
      onSubmit: handleSubmit,
    });
    return () => onSubmitActionChange(null);
  }, [onSubmitActionChange, submitLabel, canAct, canSubmit, handleSubmit]);

  useEffect(() => {
    if (hideTimerRef.current) {
      clearTimeout(hideTimerRef.current);
      hideTimerRef.current = null;
    }
    hideTimerRef.current = setTimeout(() => {
      setVisibleCandidates(showRows ? scopedCandidates : []);
      hideTimerRef.current = null;
    }, showRows ? 0 : 180);
  }, [scopedCandidates, showRows]);

  useEffect(
    () => () => {
      if (hideTimerRef.current) {
        clearTimeout(hideTimerRef.current);
        hideTimerRef.current = null;
      }
    },
    []
  );

  return (
    <div data-decision-menu className="flex w-full min-w-0 flex-col gap-1.5">
      <div
        className={cn(
          stripLayout ? "transition-all duration-200" : "-mx-1.5 transition-all duration-200",
          showRows ? "opacity-100 translate-y-0" : "opacity-0 -translate-y-1 pointer-events-none"
        )}
      >
        {showHeader && (
          <div
            className={cn(
              stripLayout
                ? "decision-strip-header px-1.5 py-1"
                : "decision-panel-header sticky top-0 z-10 px-1.5 py-1"
            )}
          >
            <DecisionSummary
              decision={decision}
              hideDescription={hideDescription}
              layout={layout}
            />
            {!stripLayout && !decision.selection_alternatives?.length && (
              <div className="decision-helper-text text-[13px] leading-snug">
                {allowPartialCompletion
                  ? t("decision.selectUpTo", { max })
                  : t("decision.selectRange", { range: min === max ? min : `${min}-${max}` })}
              </div>
            )}
            {!stripLayout && focusedToHover && (
              <div className="decision-helper-text decision-helper-text--muted text-[12px] italic leading-snug">
                {t("decision.hoveredOptions")}
              </div>
            )}
          </div>
        )}
        <div
          className={cn(
            "w-full min-w-0 transition-[max-height] duration-300 ease-out",
            stripLayout
              ? "decision-strip-scroll decision-strip-scroll--vertical-object-options overflow-x-hidden overflow-y-auto pb-1"
              : "overflow-y-auto overflow-x-hidden"
          )}
          style={stripLayout ? undefined : { maxHeight: `${optionsMaxHeight}px` }}
        >
          <div className={cn(
            stripLayout
              ? "decision-strip-options-row decision-strip-options-row--vertical-objects flex w-full min-w-full flex-col items-stretch gap-1 py-0.5 pr-1"
              : "w-full divide-y divide-[rgba(128,107,78,0.28)]"
          )}>
            {visibleGroups.map(({candidate: c, members}) => {
              const selectedMembers = members.filter(member => isObjectChosen(selected, member.id));
              const isSelected = selectedMembers.length > 0;
              const chooseGroup = () => chooseObject(nextGroupedCardChoice(members, selected, max));
              const nextId = nextGroupedCardChoice(members, selected, max);
              const nextSelection = [...selectedIds, nextId];
              const canQuickSubmit = canAct && selected.length === max - 1
                && nextId != null && !isObjectChosen(selected, nextId)
                && isObjectSelectionValid(decision, nextSelection);
              const submitGroup = () => {
                if (!canQuickSubmit) return;
                clearHover();
                clearHoverLinkedObjects();
                dispatch({ type: "select_objects", object_ids: nextSelection }, `Selected ${nextSelection.length} object(s)`);
                clearChoices?.();
              };
              const isUnavailable = !isSelected && selected.length >= max;
              const isDisabled = !canAct || !c.legal || isUnavailable;
              const controllerId = c?.object_controller != null
                ? Number(c.object_controller)
                : objectControllerById.get(String(c.id));
              const accent = getPlayerAccent(
                state?.players || [],
                controllerId ?? state?.perspective,
                state?.perspective,
                playerAccentOverrides,
              );
              return (
                <div key={c.id} className="decision-card-group">
                <ChoiceWithSubmit onSubmit={canQuickSubmit ? submitGroup : null} label={localizeCardName(c.name)}
                  highlighted={members.some(member => String(member.id) === String(hoveredObjectId))}
                  onMouseEnter={() => { hoverCard(c.id); setHoverLinkedObjects([c.id]); }}
                  onMouseLeave={clearHover}>
                <Button
                  data-decision-option-object={String(c.id)}
                  aria-pressed={isSelected}
                  variant="ghost"
                  size="sm"
                  className={cn(
                    stripLayout
                      ? STRIP_ITEM_BASE_CLASS
                      : "decision-option-row decision-option-row--panel h-8 w-full min-w-0 justify-start px-2.5 text-[13px]",
                    stripLayout && isSelected && STRIP_ITEM_ACTIVE_CLASS,
                    !stripLayout && isSelected && "is-selected",
                    isDisabled
                      && (stripLayout
                        ? STRIP_ITEM_DISABLED_CLASS
                        : "is-disabled")
                  )}
                  style={decisionOptionAccentVars(accent)}
                  disabled={isDisabled}
                  onPointerDown={(event) => {
                    if (isDisabled || event.button !== 0) return;
                    event.preventDefault();
                    chooseGroup();
                  }}
                  onClick={(event) => {
                    if (isDisabled || event.detail !== 0) return;
                    chooseGroup();
                  }}
                  onFocus={() => {
                    hoverCard(c.id);
                    setHoverLinkedObjects([c.id]);
                  }}
                  onBlur={clearHover}
                >
                  <DecisionObjectLabel objectId={c.id} object={c} nameOnly count={members.length} selectedCount={selectedMembers.length}>
                  <HighlightedDecisionText
                    className="decision-option-label"
                    text={localizeCardName(c.name)}
                    highlightText={localizeCardName(c.name)}
                  />
                  </DecisionObjectLabel>
                </Button>
                </ChoiceWithSubmit>
                {members.length > 1 && selectedMembers.length > 0 && <Button type="button" variant="ghost" size="sm"
                  className="decision-card-group-remove" disabled={!canAct}
                  aria-label={`Remove one selected ${localizeCardName(c.name)}`}
                  onClick={() => chooseObject(selectedMembers.at(-1).id, 'remove')}>−</Button>}
                </div>
              );
            })}
            {visibleCandidates.length === 0 && (
              <div className={cn(
                "decision-empty-note text-[12px] italic",
                stripLayout ? "px-2 py-1" : "px-2.5 py-2"
              )}>
                {t("decision.noLegalChoices")}
              </div>
            )}
          </div>
        </div>
      </div>
      {inlineSubmit && (
        <div className="w-full shrink-0 pt-1">
          <Button
            variant="ghost"
            size="sm"
            className={cn(
              "decision-neon-button decision-submit-button h-6 rounded-none px-2 text-[13px] font-semibold uppercase",
              stripLayout ? "w-auto ml-1" : "w-full"
            )}
            disabled={!canAct || !canSubmit}
            onPointerDown={(event) => {
              if (!canAct || !canSubmit || event.button !== 0) return;
              event.preventDefault();
              handleSubmit();
            }}
            onClick={(event) => {
              if (!canAct || !canSubmit || event.detail !== 0) return;
              handleSubmit();
            }}
          >
            {ui(submitLabel)}
          </Button>
        </div>
      )}
    </div>
  );
}
