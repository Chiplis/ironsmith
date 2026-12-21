import { isCoinCallDecision } from '@/lib/priority-policy.js';
import { Checkbox } from '@/components/ui/checkbox';
import ChoiceWithSubmit from "./ChoiceWithSubmit";
import TriggerMatchingControl from './TriggerMatchingControl';
import PriorityShortcutHint from "./PriorityShortcutHint";
import DecisionObjectLabel from "./DecisionObjectLabel";
import { isOrderingDecision, isDistributionDecision, isCounterOptionsDecision, isPaymentDecision, isSpellCastFlowDecision } from "@/lib/decision-semantics";
import useUiText from "@/i18n/useUiText";
import { translateUiText as ui } from "@/i18n/catalog";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useGame } from "@/context/GameContext";
import { getVisibleTopStackObject } from "@/lib/stack-targets";
import { useHover } from "@/context/HoverContext";
import { Button } from "@/components/ui/button";
import { ScrollArea } from "@/components/ui/scroll-area";
import { Input } from "@/components/ui/input";
import { ChevronDown, ChevronUp } from "lucide-react";
import { cn } from "@/lib/utils";
import { ManaSymbol, SymbolText } from "@/lib/mana-symbols";
import {
  buildEffectOrderingKey,
  defaultEffectOrderingOrder,
  isEffectOrderingDecision,
  normalizeEffectOrderingOrder,
  isReplacementOrderingDecision,
  effectOrderingOptionIndices,
  effectOrderingSubmitLabel,
} from "@/lib/effect-ordering";
import { normalizeDecisionText } from "./decisionText";
import { useEffectOrderingRailVisible } from "@/lib/effect-ordering-rail";
import { useTranslatedDecisionText } from "@/i18n/useTranslatedDecisionText";
import { useI18n } from "@/i18n/I18nContext";
import DecisionSummary from "./DecisionSummary";
import HighlightedDecisionText from "./HighlightedDecisionText";
import { decisionOptionAccentVars, getPlayerAccent } from "@/lib/player-colors";
import {
  buildInspectableObjectIdSet,
  buildObjectControllerById,
  buildObjectNameById,
  optionObjectIds,
  optionReferencesObject,
} from "@/lib/decision-object-meta";
import { useHoverSuppressedWhileScrolling } from "@/lib/useHoverSuppressedWhileScrolling";
import { usePointerClickGuard } from "@/lib/usePointerClickGuard";

const STRIP_ITEM_BASE_CLASS =
  "decision-option-row decision-option-row--strip h-auto min-h-8 max-w-[360px] min-w-[120px] shrink-0 justify-start self-stretch overflow-hidden px-2.5 text-left text-[12px] font-semibold whitespace-nowrap";
const STRIP_ITEM_ACTIVE_CLASS = "is-selected";
const STRIP_ITEM_DISABLED_CLASS = "is-disabled";
function isPaymentOptionDescription(text) {
  return /^\s*pay\b/i.test(String(text || ""));
}

function isLifePaymentOptionDescription(text) {
  return /^\s*pay\b.*\blife\b/i.test(String(text || ""));
}

function isCastOptionDescription(text) {
  return /^\s*cast\b/i.test(String(text || ""));
}

function isPlayOptionDescription(text) {
  return /^\s*play\b/i.test(String(text || ""));
}

function isColorChoiceDecision(decision) {
  if (!decision || decision.kind !== "select_options") return false;
  return (
    String(decision.reason || "")
      .trim()
      .toLowerCase() === "choose color"
  );
}

function isFinishManaAbilitiesOption(option) {
  return String(option?.description || "")
    .trim()
    .toLowerCase() === "finish activating mana abilities";
}

function isManaAbilityWindowDecision(decision) {
  if (!decision || decision.kind !== "select_options") return false;
  const description = String(decision.description || "").trim().toLowerCase();
  return description.startsWith("activate mana abilities before paying costs")
    && (decision.options || []).some(isFinishManaAbilitiesOption);
}

function buildContextualOptions(
  options,
  hoveredObjectId,
   { fallbackToAll = false, includedObjectIds = null } = {},
) {
  const inclusionIds = includedObjectIds instanceof Set ? includedObjectIds : null;
  const filteredOptions = inclusionIds && inclusionIds.size > 0
    ? options.filter((opt) => {
        const objectIds = optionObjectIds(opt);
        return objectIds.length === 0 || objectIds.some((id) => inclusionIds.has(id));
      })
    : options;
  const hasObjectBoundOptions = filteredOptions.some((opt) => optionObjectIds(opt).length > 0);
  if (!hasObjectBoundOptions) {
    return {
      options: filteredOptions,
      waitingForHover: false,
    };
  }

  const hasHoveredObject = hoveredObjectId != null;
  const hasMatchedHover =
    hasHoveredObject &&
    filteredOptions.some(
      (opt) => optionReferencesObject(opt, hoveredObjectId),
    );

  if (fallbackToAll && !hasMatchedHover) {
    return {
      options: filteredOptions,
      waitingForHover: false,
    };
  }

  const contextualOptions = filteredOptions.filter((opt) => {
    if (optionObjectIds(opt).length === 0) return true;
    return hasMatchedHover && optionReferencesObject(opt, hoveredObjectId);
  });

  return {
    options: contextualOptions,
    waitingForHover: !hasMatchedHover,
  };
}

function buildObjectFamilyIds(players, objectId) {
  const ids = new Set();
  if (objectId == null) return ids;

  const objectKey = String(objectId);
  ids.add(objectKey);

  for (const player of players || []) {
    for (const card of player?.battlefield || []) {
      const rootId = card?.id != null ? String(card.id) : null;
      const memberIds = Array.isArray(card?.member_ids)
        ? card.member_ids.map((memberId) => String(memberId))
        : [];
      const familyIds = rootId ? [rootId, ...memberIds] : memberIds;
      if (!familyIds.includes(objectKey)) continue;
      for (const id of familyIds) ids.add(id);
      return ids;
    }
  }

  return ids;
}

function optionsSignature(options) {
  return (options || [])
    .map(
      (option) =>
        `${Number(option?.index)}:${String(option?.description || "")}`,
    )
    .join("|");
}

function buildPaymentOptionGroups(options, players) {
  const familyByObjectId = new Map();
  for (const player of players || []) {
    for (const card of player?.battlefield || []) {
      const familyIds = [card?.id, ...(card?.member_ids || [])]
        .filter((id) => id != null)
        .map(String);
      if (familyIds.length === 0) continue;
      const familyKey = familyIds.slice().sort().join(",");
      for (const id of familyIds) familyByObjectId.set(id, familyKey);
    }
  }

  const groups = new Map();
  const ordered = [];
  for (const option of options || []) {
    const objectId = option?.object_id == null ? null : String(option.object_id);
    const familyKey = objectId ? familyByObjectId.get(objectId) : null;
    if (!familyKey) {
      ordered.push(option);
      continue;
    }
    const actionKey = String(option.description || "").trim().toLowerCase();
    const key = `${familyKey}|${actionKey}`;
    let group = groups.get(key);
    if (!group) {
      group = { ...option, grouped_options: [option], group_count: 1 };
      groups.set(key, group);
      ordered.push(group);
    } else {
      group.grouped_options.push(option);
      group.group_count += 1;
      if (group.legal === false && option.legal !== false) {
        group.index = option.index;
        group.object_id = option.object_id;
        group.legal = option.legal;
      }
    }
  }
  return ordered;
}

function optionAccent(state, objectControllerById, opt, accentOverrides = null) {
  const objectId = opt?.object_id;
  const controllerId =
    objectId != null && opt?.object_controller != null
      ? Number(opt.object_controller)
      : objectId != null
        ? objectControllerById.get(String(objectId))
        : null;
  return getPlayerAccent(
    state?.players || [],
    controllerId ?? state?.perspective,
    state?.perspective,
    accentOverrides,
  );
}

const COLOR_OPTION_SYMBOLS = { White: "W", Blue: "U", Black: "B", Red: "R", Green: "G" };

function optionLabelContent(
  objectNameById,
  opt,
  onInspectObject = null,
  localizeText = (text) => text,
  shortcut = null,
  colorChoice = false,
) {
  const normalizedText = localizeText(normalizeDecisionText(opt.description));
  // A color choice offers mana colors: show the color's mana symbol, centered,
  // and keep the (localized) color name for assistive tech and the tooltip.
  const colorCode = colorChoice ? COLOR_OPTION_SYMBOLS[String(opt.description || "").trim()] : null;
  if (colorCode) {
    return (
      <span className="decision-option-color-symbol flex w-full items-center justify-center" role="img" aria-label={normalizedText} title={normalizedText}>
        <ManaSymbol sym={colorCode} size={28} />
      </span>
    );
  }
  const objectName =
    opt?.object_id != null
      ? objectNameById.get(String(opt.object_id)) || ""
      : "";
  const relatedObjectIds = Array.isArray(opt?.related_object_ids)
    ? opt.related_object_ids
    : null;
  const relatedNames = relatedObjectIds
    ? relatedObjectIds
        .map((id) => objectNameById.get(String(id)) || `Object #${id}`)
        .filter(Boolean)
    : [];
  const relatedText = relatedObjectIds
    ? relatedNames.length > 0
      ? relatedNames.join(", ")
      : "Empty pile"
    : "";

  const label = (
    <span>
      <HighlightedDecisionText
      className="decision-option-label"
      text={normalizedText}
      highlightText={objectName}
      onHighlightClick={objectName && opt?.object_id != null && onInspectObject
        ? (event) => onInspectObject(opt.object_id, event.currentTarget)
        : null}
    />
      <PriorityShortcutHint number={shortcut} />
    </span>
  );

  if (!relatedText) return label;

  return (
    <span className="flex min-w-0 flex-col items-start gap-0.5 whitespace-normal leading-tight">
      {ui(label)}
      <span className="max-w-full truncate text-[11px] font-medium opacity-75">
        {relatedText}
      </span>
    </span>
  );
}

function inspectableHoverObjectId(inspectableObjectIds, objectId) {
  if (objectId == null) return null;
  const normalizedId = String(objectId);
  return inspectableObjectIds.has(normalizedId) ? normalizedId : null;
}

function useAnimatedRows(rows, showRows, hideDelayMs = 180) {
  const [visibleRows, setVisibleRows] = useState(rows);
  const hideTimerRef = useRef(null);

  useEffect(() => {
    if (hideTimerRef.current) {
      clearTimeout(hideTimerRef.current);
      hideTimerRef.current = null;
    }

    hideTimerRef.current = setTimeout(
      () => {
        setVisibleRows(showRows ? rows : []);
        hideTimerRef.current = null;
      },
      showRows ? 0 : hideDelayMs,
    );
  }, [rows, showRows, hideDelayMs]);

  useEffect(
    () => () => {
      if (hideTimerRef.current) {
        clearTimeout(hideTimerRef.current);
        hideTimerRef.current = null;
      }
    },
    [],
  );

  return visibleRows;
}

function useHorizontalWheelScroll(enabled) {
  const nodeRef = useRef(null);

  const attachRef = useCallback((node) => {
    nodeRef.current = node;
  }, []);

  const handleWheel = useCallback(
    (event) => {
      if (!enabled) return;
      const node = nodeRef.current;
      if (!node) return;
      if (node.scrollWidth <= node.clientWidth + 1) return;

      const primaryDelta =
        Math.abs(event.deltaX) > Math.abs(event.deltaY)
          ? event.deltaX
          : event.deltaY;
      if (Math.abs(primaryDelta) < 0.5) return;

      event.preventDefault();
      node.scrollBy({
        left: primaryDelta,
        behavior: "auto",
      });
    },
    [enabled],
  );

  useEffect(() => {
    const node = nodeRef.current;
    if (!enabled || !node) return undefined;

    node.addEventListener("wheel", handleWheel, { passive: false });
    return () => {
      node.removeEventListener("wheel", handleWheel);
    };
  }, [enabled, handleWheel]);

  return attachRef;
}

function HoverHint({ text }) {
  return (
    <div className="decision-helper-text decision-helper-text--muted px-1 pb-0.5 text-[12px] italic leading-snug">
      {text}
    </div>
  );
}

function OptionButton({
  opt,
  content = null,
  canAct,
  onClick,
  onSubmit,
  isHighlighted,
  isSelected,
  onMouseEnter,
  onMouseLeave,
  horizontal = false,
  className = "",
  accent = null,
}) {
  const disabled = !canAct || opt.legal === false;
  const { registerPointerDown, shouldHandleClick } = usePointerClickGuard();

  return (
    <ChoiceWithSubmit onSubmit={!disabled ? onSubmit : null} label={opt.description} highlighted={isHighlighted}
      onMouseEnter={onMouseEnter} onMouseLeave={onMouseLeave}>
    <Button
      type="button"
      variant="ghost"
      size="sm"
      className={cn(
        horizontal
          ? STRIP_ITEM_BASE_CLASS
          : "decision-option-row decision-option-row--panel h-auto min-h-8 w-full min-w-0 justify-start overflow-hidden px-2.5 py-1.5 text-left text-[13px] whitespace-normal",
        horizontal && isSelected && STRIP_ITEM_ACTIVE_CLASS,
        !horizontal && isSelected && "is-selected",
        horizontal && !isSelected && isHighlighted && "is-highlighted",
        !horizontal && !isSelected && isHighlighted && "is-highlighted",
        disabled && (horizontal ? STRIP_ITEM_DISABLED_CLASS : "is-disabled"),
        className,
      )}
      style={decisionOptionAccentVars(accent)}
      aria-pressed={isSelected}
      // An option that stands for an object: hovering it is a request to see
      // that card, which the preview's panel guard has to let through.
      data-decision-option-object={opt?.object_id != null ? String(opt.object_id) : undefined}
      disabled={disabled}
      onPointerDown={(e) => {
        if (disabled || !registerPointerDown(e)) return;
        // Trigger as early as possible so option picks are not lost to
        // document-level pointerup handlers used by hand-drag interactions.
        e.preventDefault();
        e.stopPropagation();
        onClick?.();
      }}
      onClick={(e) => {
        if (disabled || !shouldHandleClick(e)) return;
        onClick?.();
      }}
    >
      <DecisionObjectLabel objectId={opt.object_id} object={opt}>
        {content || <SymbolText text={normalizeDecisionText(opt.description)} />}
      </DecisionObjectLabel>
    </Button>
    </ChoiceWithSubmit>
  );
}

function SubmitButton({ canAct, disabled, onClick, children }) {
  return (
    <Button
      variant="ghost"
      size="sm"
      className="decision-neon-button decision-submit-button group h-auto min-h-6 shrink-0 justify-start rounded-none px-2 py-1 text-left text-[14px] font-bold uppercase whitespace-normal"
      disabled={!canAct || disabled}
      onClick={onClick}
    >
      <span className="inline-block transition-transform duration-200 group-hover:translate-x-0.5">
        {children}
      </span>
    </Button>
  );
}

function SectionHeader({ text }) {
  return (
    <h4 className="decision-section-header m-0 px-1 py-0.5 text-[12px] font-bold uppercase tracking-wider">
      {text}
    </h4>
  );
}

function Description({ decision, hideDescription = false, layout = "panel" }) {
  return (
    <DecisionSummary
      decision={decision}
      hideDescription={hideDescription}
      layout={layout}
    />
  );
}

function useExternalSubmitAction(onSubmitActionChange, action) {
  useEffect(() => {
    if (!onSubmitActionChange) return undefined;
    onSubmitActionChange(action || null);
    return () => onSubmitActionChange(null);
  }, [onSubmitActionChange, action]);
}

export default function SelectOptionsDecision({
  decision,
  canAct,
  selectedObjectId = null,
  inspectorOracleTextHeight = 0,
  inlineSubmit = true,
  onSubmitActionChange = null,
  hideDescription = false,
  layout = "panel",
  toolbarSearchTarget = null,
}) {
  // Dispatch to sub-type based on decision metadata
  if (isOrderingDecision(decision) || isReplacementOrderingDecision(decision)) {
    return (
      <OrderingDecision
        decision={decision}
        canAct={canAct}
        inlineSubmit={inlineSubmit}
        onSubmitActionChange={onSubmitActionChange}
        hideDescription={hideDescription}
        layout={layout}
      />
    );
  }
  if (isDistributionDecision(decision)) {
    return (
      <DistributeDecision
        decision={decision}
        canAct={canAct}
        inlineSubmit={inlineSubmit}
        onSubmitActionChange={onSubmitActionChange}
        hideDescription={hideDescription}
        layout={layout}
      />
    );
  }
  if (isCounterOptionsDecision(decision)) {
    return (
      <CountersDecision
        decision={decision}
        canAct={canAct}
        inlineSubmit={inlineSubmit}
        onSubmitActionChange={onSubmitActionChange}
        hideDescription={hideDescription}
        layout={layout}
      />
    );
  }
  const hasRepeatableOption = (decision.options || []).some(
    (opt) => opt.repeatable,
  );
  if (decision.repeatable || hasRepeatableOption) {
    const repeatableDecisionKey = `${decision.description || ""}|${decision.source_id || ""}|${decision.min || 0}|${decision.max || 0}|${optionsSignature(decision.options || [])}`;
    return (
      <RepeatableDecision
        key={repeatableDecisionKey}
        decision={decision}
        canAct={canAct}
        inlineSubmit={inlineSubmit}
        onSubmitActionChange={onSubmitActionChange}
        hideDescription={hideDescription}
        layout={layout}
      />
    );
  }

  const min = decision.min ?? 1;
  const max = decision.max ?? 1;

  if (min === 1 && max === 1) {
    return (
      <SingleSelectDecision
        decision={decision}
        canAct={canAct}
        selectedObjectId={selectedObjectId}
        onSubmitActionChange={onSubmitActionChange}
        hideDescription={hideDescription}
        layout={layout}
        toolbarSearchTarget={toolbarSearchTarget}
      />
    );
  }

  return (
    <MultiSelectDecision
      decision={decision}
      canAct={canAct}
      selectedObjectId={selectedObjectId}
      inspectorOracleTextHeight={inspectorOracleTextHeight}
      inlineSubmit={inlineSubmit}
      onSubmitActionChange={onSubmitActionChange}
      hideDescription={hideDescription}
      layout={layout}
    />
  );
}

function SingleSelectDecision({
  decision,
  canAct,
  selectedObjectId = null,
  onSubmitActionChange = null,
  hideDescription = false,
  layout = "panel",
  toolbarSearchTarget = null,
}) {
  const ui = useUiText();
  const { dispatch, state, playerAccentOverrides, priorityPolicy } = useGame();
  const coinCall = isCoinCallDecision(decision);
  const [rememberCoinChoice, setRememberCoinChoice] = useState(false);
  const submitOption = useCallback((option) => {
    if (!canAct || option.legal === false) return;
    if (coinCall && rememberCoinChoice) priorityPolicy?.setCoinChoice(option.description, state);
    dispatch({ type: "select_options", option_indices: [option.index] }, option.description);
  }, [canAct, coinCall, rememberCoinChoice, priorityPolicy, state, dispatch]);
  const { t } = useI18n();
  // Option labels quote the source card's costs, so they follow its localized text.
  const localizeDecisionText = useTranslatedDecisionText(decision);
  const {
    hoveredObjectId,
    hoverCard,
    clearHover,
    showAnchoredCardPreview,
  } = useHover();
  const { attachScrollableRef } =
    useHoverSuppressedWhileScrolling({
      onScrollStart: clearHover,
    });
  const stripLayout = layout === "strip";
  const mobileOverlayLayout = layout === "mobile-overlay";
  const compactStripLayout =
    stripLayout
    && typeof window !== "undefined"
    && window.matchMedia("(max-width: 720px) and (orientation: portrait)").matches;
  const attachHorizontalWheelRef = useHorizontalWheelScroll(
    stripLayout && !compactStripLayout,
  );
  const attachStripScrollRef = useCallback(
    (node) => {
      attachScrollableRef(node);
      attachHorizontalWheelRef(node);
    },
    [attachScrollableRef, attachHorizontalWheelRef],
  );
  const objectNameById = useMemo(() => buildObjectNameById(state), [state]);
  const objectControllerById = useMemo(
    () => buildObjectControllerById(state),
    [state],
  );
  const options = useMemo(() => decision.options || [], [decision.options]);
  useEffect(() => {
    const onLookCardChoice = (event) => {
      if (!canAct) return;
      const index = event?.detail?.optionIndex;
      const option = options.find((candidate) => String(candidate.index) === String(index));
      if (option?.legal === false) return;
      if (option) submitOption(option);
    };
    window.addEventListener("ironsmith:select-option-choice", onLookCardChoice);
    return () => window.removeEventListener("ironsmith:select-option-choice", onLookCardChoice);
  }, [canAct, submitOption, options]);
  const decisionDescription = String(decision?.description || "");
  const normalizedDecisionDescription = decisionDescription.trim().toLowerCase();
  const searchResetKey = `${decisionDescription}|${decision?.source_id || ""}|${optionsSignature(options)}`;
  const [searchState, setSearchState] = useState({ key: "", query: "" });
  const searchQuery =
    searchState.key === searchResetKey ? searchState.query : "";
  const paymentDecision = useMemo(
    () => isPaymentDecision(decision),
    [decision],
  );
  const manaAbilityWindowDecision = useMemo(
    () => isManaAbilityWindowDecision(decision),
    [decision],
  );
  const castFlowDecision = useMemo(
    () => isSpellCastFlowDecision(decision),
    [decision],
  );
  const finishManaAbilitiesOption = useMemo(
    () => options.find(isFinishManaAbilitiesOption) || null,
    [options],
  );
  const payOption = useMemo(
    () =>
      options.find((opt) => isPaymentOptionDescription(opt.description)) ||
      null,
    [options],
  );
  const autoSubmitPayOption = useMemo(
    () =>
      payOption && !isLifePaymentOptionDescription(payOption.description)
        ? payOption
        : null,
    [payOption],
  );
  const searchableLargeOptionDecision =
    normalizedDecisionDescription === "choose a card name"
    || (options.length >= 200 && options.every((opt) => opt?.object_id == null));
  const spellCastPaymentDecision = useMemo(() => {
    if (!paymentDecision) return false;
    const topStackObject = getVisibleTopStackObject(state);
    if (!topStackObject || topStackObject.ability_kind) return false;
    if (
      decision?.source_name &&
      topStackObject.name &&
      decision.source_name !== topStackObject.name
    ) {
      return false;
    }
    return true;
  }, [paymentDecision, state, decision?.source_name]);
  const colorChoiceDecision = useMemo(
    () => isColorChoiceDecision(decision),
    [decision],
  );
  const showDescription =
    !hideDescription && !(stripLayout && colorChoiceDecision);
  const canSubmitPayment =
    canAct && !!autoSubmitPayOption && autoSubmitPayOption.legal !== false;
  const paymentProgressLabel = canSubmitPayment
    ? t("decision.submit", { progress: "1/1" })
    : t("decision.submit", { progress: "0/1" });
  const submitPayment = useCallback(() => {
    if (!autoSubmitPayOption || autoSubmitPayOption.legal === false) return;
    dispatch(
      { type: "select_options", option_indices: [autoSubmitPayOption.index] },
      autoSubmitPayOption.description || "Submit",
    );
  }, [dispatch, autoSubmitPayOption]);
  const canFinishManaAbilities = canAct
    && !!finishManaAbilitiesOption
    && finishManaAbilitiesOption.legal !== false;
  const finishManaAbilities = useCallback(() => {
    if (!finishManaAbilitiesOption || finishManaAbilitiesOption.legal === false) return;
    dispatch(
      { type: "select_options", option_indices: [finishManaAbilitiesOption.index] },
      finishManaAbilitiesOption.description,
    );
  }, [dispatch, finishManaAbilitiesOption]);
  const groupEquivalentOptions = paymentDecision || manaAbilityWindowDecision;
  const displayOptions = useMemo(() => {
    let visible = manaAbilityWindowDecision
      ? options.filter((opt) => !isFinishManaAbilitiesOption(opt))
      : paymentDecision
        ? options.filter(
          (opt) =>
            opt.index !== autoSubmitPayOption?.index ||
            isLifePaymentOptionDescription(opt.description),
          )
        : options;

    if (!searchableLargeOptionDecision) {
      return groupEquivalentOptions
        ? buildPaymentOptionGroups(visible, state?.players)
        : visible;
    }

    const normalizedQuery = String(searchQuery || "").trim().toLowerCase();
    if (!normalizedQuery) {
      return visible.slice(0, 80);
    }

    const matches = visible
      .filter((opt) =>
        String(opt.description || "").toLowerCase().includes(normalizedQuery),
      )
      .slice(0, 200);
    return groupEquivalentOptions
      ? buildPaymentOptionGroups(matches, state?.players)
      : matches;
  }, [
    options,
    manaAbilityWindowDecision,
    paymentDecision,
    groupEquivalentOptions,
    autoSubmitPayOption,
    searchableLargeOptionDecision,
    searchQuery,
    state?.players,
  ]);
  const searchSummary = useMemo(() => {
    if (!searchableLargeOptionDecision) return "";
    const normalizedQuery = String(searchQuery || "").trim();
    if (!normalizedQuery) {
      return `Showing first ${displayOptions.length} of ${options.length} options. Type to search.`;
    }
    return `Showing ${displayOptions.length} matching option${displayOptions.length === 1 ? "" : "s"}.`;
  }, [searchQuery, searchableLargeOptionDecision, displayOptions.length, options.length]);
  const searchPlaceholder =
    normalizedDecisionDescription === "choose a card name"
      ? "Search card names"
      : "Search options";
  const searchField = searchableLargeOptionDecision ? (
    <div className={cn("decision-search-field", stripLayout && toolbarSearchTarget ? "decision-search-field--toolbar" : "px-1.5 pb-1")}>
      <Input
        value={searchQuery}
        onChange={(event) =>
          setSearchState({ key: searchResetKey, query: event.target.value })
        }
        placeholder={ui(searchPlaceholder)}
        className="decision-inline-input h-8 w-full bg-transparent text-[13px]"
      />
      <div className={cn("px-1 pt-1 text-[11px] text-[#bfae8e]", stripLayout && toolbarSearchTarget && "sr-only")}>
        {ui(searchSummary)}
      </div>
    </div>
  ) : null;
  const renderedSearchField = searchField && stripLayout && toolbarSearchTarget
    ? createPortal(searchField, toolbarSearchTarget)
    : searchField;
  const selectedObjectFamilyIds = useMemo(
    () => buildObjectFamilyIds(state?.players, selectedObjectId),
    [selectedObjectId, state?.players]
  );
  const [menuHovered, setMenuHovered] = useState(false);
  const activeObjectId = menuHovered ? null : hoveredObjectId ?? null;
  const legalDisplayOptions = useMemo(
    () => displayOptions.filter((opt) => opt.legal !== false),
    [displayOptions],
  );
  const singleLegalOption = useMemo(
    () => (legalDisplayOptions.length === 1 ? legalDisplayOptions[0] : null),
    [legalDisplayOptions],
  );
  const canSubmitSingle = canAct && !!singleLegalOption;
  const submitSingle = useCallback(() => {
    if (!singleLegalOption || singleLegalOption.legal === false) return;
    submitOption(singleLegalOption);
  }, [submitOption, singleLegalOption]);
  const singleSubmitLabel = useMemo(() => {
    if (!singleLegalOption) return t("decision.submitPlain");
    const description = String(singleLegalOption.description || "").trim();
    if (castFlowDecision && isCastOptionDescription(description)) return t("decision.cast");
    if (castFlowDecision && isPlayOptionDescription(description)) return t("decision.play");
    return t("decision.submit", { progress: "1/1" });
  }, [singleLegalOption, castFlowDecision, t]);
  const contextual = useMemo(
    () => {
      // Keep menu rows stable while the pointer inspects their cards.
      // A mana-ability window is a single global payment step. Its sources
      // must not be narrowed to the permanent that started the activation or
      // to the card currently under the pointer.
      if (manaAbilityWindowDecision || menuHovered) {
        return {
          options: displayOptions,
          waitingForHover: false,
        };
      }
      return buildContextualOptions(displayOptions, activeObjectId, {
        fallbackToAll: stripLayout,
        includedObjectIds: stripLayout && hoveredObjectId == null ? selectedObjectFamilyIds : null,
      });
    },
    [
      activeObjectId,
      displayOptions,
      hoveredObjectId,
      manaAbilityWindowDecision,
      menuHovered,
      selectedObjectFamilyIds,
      stripLayout,
    ],
  );
  const animatedVisibleOptions = useAnimatedRows(
    contextual.options,
    contextual.options.length > 0,
  );
  // Mana sources change after every activation. Render the replacement list
  // synchronously so stale source rows do not flash between snapshots.
  const visibleOptions = manaAbilityWindowDecision
    ? contextual.options
    : animatedVisibleOptions;
  const showHoverHint =
    contextual.waitingForHover && options.some((opt) => opt.object_id != null);
  const showHeader = !stripLayout && !mobileOverlayLayout;
  const submitAction = useMemo(() => {
    if (manaAbilityWindowDecision) {
      return {
        label: "Finish Activating Mana Abilities",
        disabled: !canFinishManaAbilities,
        onSubmit: finishManaAbilities,
      };
    }
    if (paymentDecision) {
      return {
        label:
          spellCastPaymentDecision || castFlowDecision
            ? "Cast"
            : paymentProgressLabel,
        disabled: !canSubmitPayment,
        onSubmit: submitPayment,
      };
    }
    if (singleLegalOption) {
      return {
        label: singleSubmitLabel,
        disabled: !canSubmitSingle,
        onSubmit: submitSingle,
      };
    }
    return null;
  }, [
    manaAbilityWindowDecision,
    canFinishManaAbilities,
    finishManaAbilities,
    paymentDecision,
    spellCastPaymentDecision,
    castFlowDecision,
    paymentProgressLabel,
    canSubmitPayment,
    submitPayment,
    singleLegalOption,
    singleSubmitLabel,
    canSubmitSingle,
    submitSingle,
  ]);
  useExternalSubmitAction(onSubmitActionChange, submitAction);

  return (
    <div data-decision-menu onMouseEnter={() => setMenuHovered(true)} onMouseLeave={() => setMenuHovered(false)} className={cn("flex w-full min-w-0 flex-col gap-1", mobileOverlayLayout && "min-h-0 flex-1 gap-2")}>
      <div className={cn("min-w-0 transition-all duration-200", mobileOverlayLayout && "flex min-h-0 flex-1 flex-col")}>
        {showHeader && (
          <div
            className={cn(
              stripLayout
                ? "decision-strip-header px-1.5 py-1"
                : "decision-panel-header sticky top-0 z-10 px-1.5 py-1",
            )}
          >
            {!paymentDecision && showDescription && (
              <Description
                decision={decision}
                hideDescription={hideDescription}
                layout={layout}
              />
            )}
            {!stripLayout && showHoverHint && (
              <HoverHint text={ui("Hover or select a related card to show its available choices.")} />
            )}
          </div>
        )}
        {coinCall && (
          <label className="flex items-center gap-2 px-2 py-1 text-[12px]">
            <Checkbox checked={rememberCoinChoice} disabled={!canAct}
              onCheckedChange={checked => setRememberCoinChoice(Boolean(checked))} />
            {ui("Remember my choice for future coin flips")}
          </label>
        )}
        {renderedSearchField}
        <div
          className={cn(
            "w-full min-w-0 max-w-full",
            stripLayout && !compactStripLayout
              ? "decision-strip-scroll overflow-x-auto overflow-y-hidden pb-1"
              : mobileOverlayLayout
                ? "flex-1 min-h-0 overflow-hidden"
                : "decision-options-panel",
          )}
          ref={stripLayout ? attachStripScrollRef : attachScrollableRef}
        >
          <div
            className={cn(
              stripLayout && !compactStripLayout
                ? "decision-strip-options-row flex w-max min-w-full flex-nowrap items-center gap-1.5 overflow-visible py-0.5 pr-1"
                : mobileOverlayLayout
                  ? "w-full divide-y divide-[rgba(128,107,78,0.28)] overflow-y-auto"
                  : "w-full divide-y divide-[rgba(128,107,78,0.28)] max-h-[220px] overflow-y-auto",
            )}
          >
            {visibleOptions.map((opt) => {
              const objId =
                opt.object_id != null ? String(opt.object_id) : null;
              return (
                <OptionButton
                  key={opt.index}
                  opt={opt}
                  content={
                    <span className="flex min-w-0 w-full items-center gap-2">
                      {optionLabelContent(
                        objectNameById,
                        opt,
                        showAnchoredCardPreview,
                        localizeDecisionText,
                    decision.choice_kind === "boolean" ? (opt.index === 1 ? "3" : opt.index === 0 ? "4" : null) : null,
                    decision.choice_kind === "colors",
                      )}
                      {opt.group_count > 1 && (
                        <span
                          className="decision-option-group-count ml-auto shrink-0"
                          aria-label={ui("{0} equivalent options", { 0: opt.group_count })}
                        >
                          x{opt.group_count}
                        </span>
                      )}
                    </span>
                  }
                  canAct={canAct}
                  isHighlighted={
                    objId != null && String(activeObjectId) === objId
                  }
                  horizontal={stripLayout && !compactStripLayout}
                  className={mobileOverlayLayout ? "decision-option-row--mobile-overlay" : ""}
                  accent={optionAccent(
                    state,
                    objectControllerById,
                    opt,
                    playerAccentOverrides,
                  )}
                  onMouseEnter={() => objId && hoverCard(objId)}
                  onMouseLeave={() => objId && clearHover()}
                  onSubmit={() => {
                    if (!canAct || opt.legal === false) return;
                    clearHover();
                    submitOption(opt);
                  }}
                  onClick={() => {
                    const selectedOption = opt.grouped_options?.find(
                      (candidate) => candidate.legal !== false,
                    ) || opt;
                    submitOption(selectedOption);
                  }}
                />
              );
            })}
            {!showHoverHint && visibleOptions.length === 0 && (
              <div
                className={cn(
                  "decision-empty-note text-[12px] italic",
                  stripLayout ? "px-2 py-1 whitespace-nowrap" : "px-2.5 py-2",
                )}
              >
                {paymentDecision
                  ? ui("No additional payment actions.")
                  : manaAbilityWindowDecision
                    ? ui("No mana abilities available.")
                  : ui("No legal choices.")}
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}

function MultiSelectDecision({
  decision,
  canAct,
  selectedObjectId = null,
  inspectorOracleTextHeight = 0,
  inlineSubmit = true,
  onSubmitActionChange = null,
  hideDescription = false,
  layout = "panel",
}) {
  const ui = useUiText();
  const { dispatch, state, playerAccentOverrides } = useGame();
  const { t } = useI18n();
  // Option labels quote the source card's costs, so they follow its localized text.
  const localizeDecisionText = useTranslatedDecisionText(decision);
  const {
    hoveredObjectId,
    hoverCard,
    clearHover,
    showAnchoredCardPreview,
  } = useHover();
  const { attachScrollableRef } =
    useHoverSuppressedWhileScrolling({
      onScrollStart: clearHover,
    });
  const objectNameById = useMemo(() => buildObjectNameById(state), [state]);
  const objectControllerById = useMemo(
    () => buildObjectControllerById(state),
    [state],
  );
  const rawOptions = useMemo(() => decision.options || [], [decision.options]);
  const paymentDecision = useMemo(
    () => isPaymentDecision(decision),
    [decision],
  );
  const colorChoiceDecision = useMemo(
    () => isColorChoiceDecision(decision),
    [decision],
  );
  const stripLayout = layout === "strip";
  const verticalStripOptions = stripLayout && !colorChoiceDecision;
  const mobileOverlayLayout = layout === "mobile-overlay";
  const attachHorizontalWheelRef = useHorizontalWheelScroll(
    stripLayout && !verticalStripOptions,
  );
  const attachStripScrollRef = useCallback(
    (node) => {
      attachScrollableRef(node);
      attachHorizontalWheelRef(node);
    },
    [attachScrollableRef, attachHorizontalWheelRef],
  );
  const showDescription =
    !hideDescription && !(stripLayout && colorChoiceDecision);
  const options = useMemo(
    () =>
      paymentDecision
        ? rawOptions.filter(
            (opt) => !isPaymentOptionDescription(opt.description),
          )
        : rawOptions,
    [rawOptions, paymentDecision],
  );
  const [selected, setSelected] = useState(new Set());
  const selectedObjectFamilyIds = useMemo(
    () => buildObjectFamilyIds(state?.players, selectedObjectId),
    [selectedObjectId, state?.players]
  );
  const [menuHovered, setMenuHovered] = useState(false);
  const activeObjectId = menuHovered ? null : hoveredObjectId ?? null;
  const min = decision.min ?? 0;
  const max = decision.max ?? options.length;
  const optionsMaxHeight = useMemo(() => {
    const oracleHeight = Number(inspectorOracleTextHeight);
    if (!Number.isFinite(oracleHeight) || oracleHeight <= 0) return 360;
    const dynamicMax = Math.round(420 - oracleHeight * 0.55);
    return Math.max(180, Math.min(360, dynamicMax));
  }, [inspectorOracleTextHeight]);
  const contextual = useMemo(
    () =>
      menuHovered ? { options, waitingForHover: false } : buildContextualOptions(options, activeObjectId, {
        fallbackToAll: stripLayout,
        includedObjectIds: stripLayout && hoveredObjectId == null ? selectedObjectFamilyIds : null,
      }),
    [activeObjectId, hoveredObjectId, menuHovered, options, selectedObjectFamilyIds, stripLayout],
  );
  const visibleOptions = useAnimatedRows(
    contextual.options,
    contextual.options.length > 0,
  );
  const visibleOptionIndexSet = useMemo(
    () => new Set(visibleOptions.map((opt) => opt.index)),
    [visibleOptions],
  );
  const hiddenSelectedCount = useMemo(
    () =>
      Array.from(selected).filter((idx) => !visibleOptionIndexSet.has(idx))
        .length,
    [selected, visibleOptionIndexSet],
  );
  const showHoverHint =
    contextual.waitingForHover && options.some((opt) => opt.object_id != null);
  const showHeader = !stripLayout && !mobileOverlayLayout;

  const toggle = useCallback((index) => {
    setSelected((prev) => {
      const next = new Set(prev);
      if (next.has(index)) next.delete(index);
      else if (next.size < max) next.add(index);
      return next;
    });
  }, [max]);
  useEffect(() => {
    const onLookCardChoice = (event) => {
      if (!canAct) return;
      const index = event?.detail?.optionIndex;
      if (index == null) return;
      const option = options.find((candidate) => String(candidate.index) === String(index));
      if (option?.legal !== false) toggle(option.index);
    };
    window.addEventListener("ironsmith:select-option-choice", onLookCardChoice);
    return () => window.removeEventListener("ironsmith:select-option-choice", onLookCardChoice);
  }, [canAct, options, toggle]);
  const canSubmit = canAct && selected.size >= min && selected.size <= max;
  const selectedIndices = useMemo(() => Array.from(selected), [selected]);
  const submitLabel = useMemo(() => t("decision.submit", { progress: selected.size }), [selected.size, t]);
  const handleSubmit = useCallback(() => {
    dispatch(
      { type: "select_options", option_indices: selectedIndices },
      `Selected ${selectedIndices.length} option(s)`,
    );
  }, [dispatch, selectedIndices]);
  const submitAction = useMemo(
    () => ({
      label: submitLabel,
      disabled: !canSubmit,
      onSubmit: handleSubmit,
    }),
    [submitLabel, canSubmit, handleSubmit],
  );
  useExternalSubmitAction(onSubmitActionChange, submitAction);

  return (
    <div data-decision-menu onMouseEnter={() => setMenuHovered(true)} onMouseLeave={() => setMenuHovered(false)} className={cn("flex w-full min-w-0 flex-col gap-1.5", mobileOverlayLayout && "min-h-0 flex-1 gap-2")}>
      <div
        className={cn(
          stripLayout
            ? "min-w-0 transition-all duration-200"
            : mobileOverlayLayout
              ? "min-h-0 flex flex-1 flex-col transition-all duration-200"
              : "-mx-1.5 transition-all duration-200",
        )}
      >
        {showHeader && (
          <div
            className={cn(
              stripLayout
                ? "decision-strip-header px-1.5 py-1"
                : "decision-panel-header sticky top-0 z-10 px-1.5 py-1",
            )}
          >
            {!paymentDecision && showDescription && (
              <Description
                decision={decision}
                hideDescription={hideDescription}
                layout={layout}
              />
            )}
            {!stripLayout && (
              <SectionHeader
                text={`Select ${min === max ? min : `${min}–${max}`}`}
              />
            )}
            {!stripLayout && showHoverHint && (
              <HoverHint text={ui("Hover or select a related card to show its choices. You can keep previous selections.")} />
            )}
          </div>
        )}
        <div
          ref={stripLayout ? attachStripScrollRef : attachScrollableRef}
          className={cn(
            "w-full min-w-0 max-w-full transition-[max-height] duration-300 ease-out",
            stripLayout
              ? verticalStripOptions
                ? "decision-strip-scroll decision-strip-scroll--vertical-options overflow-x-hidden overflow-y-auto pb-1"
                : "decision-strip-scroll overflow-x-auto overflow-y-hidden pb-1"
              : mobileOverlayLayout
                ? "flex-1 min-h-0 overflow-y-auto overflow-x-hidden"
                : "overflow-y-auto overflow-x-hidden",
          )}
          style={
            stripLayout || mobileOverlayLayout ? undefined : { maxHeight: `${optionsMaxHeight}px` }
          }
        >
          <div
            className={cn(
              stripLayout
                ? verticalStripOptions
                  ? "decision-strip-options-row decision-strip-options-row--vertical flex w-full min-w-full flex-col items-stretch gap-1 py-0.5 pr-1"
                  : "decision-strip-options-row flex w-max min-w-full flex-nowrap items-center gap-1.5 py-0.5 pr-1"
                : "w-full divide-y divide-[rgba(128,107,78,0.28)]",
            )}
          >
            {visibleOptions.map((opt) => {
              const objId =
                opt.object_id != null ? String(opt.object_id) : null;
              const isHighlighted =
                objId != null && String(activeObjectId) === objId;
              const isSelected = selected.has(opt.index);
              return (
                <OptionButton
                  key={opt.index}
                  opt={opt}
                  content={optionLabelContent(
                    objectNameById,
                    opt,
                    showAnchoredCardPreview,
                    localizeDecisionText,
                    decision.choice_kind === "boolean" ? (opt.index === 1 ? "3" : opt.index === 0 ? "4" : null) : null,
                    decision.choice_kind === "colors",
                  )}
                  canAct={canAct}
                  isHighlighted={isHighlighted}
                  isSelected={isSelected}
                  horizontal={stripLayout}
                  className={verticalStripOptions ? "decision-option-row--vertical-select" : mobileOverlayLayout ? "decision-option-row--mobile-overlay" : ""}
                  accent={optionAccent(
                    state,
                    objectControllerById,
                    opt,
                    playerAccentOverrides,
                  )}
                  onMouseEnter={() => objId && hoverCard(objId)}
                  onMouseLeave={() => objId && clearHover()}
                  onSubmit={canAct && opt.legal !== false && !isSelected && selected.size === max - 1 && max >= min
                    ? () => {
                      clearHover();
                      dispatch({ type: "select_options", option_indices: [...selectedIndices, opt.index] }, `Selected ${max} option(s)`);
                    } : null}
                  onClick={() => opt.legal !== false && toggle(opt.index)}
                />
              );
            })}
            {!stripLayout && hiddenSelectedCount > 0 && (
              <div
                className={cn(
                  "decision-helper-text decision-helper-text--muted text-[12px]",
                  stripLayout ? "px-2 py-1 whitespace-nowrap" : "px-2.5 py-1",
                )}
              >
                {hiddenSelectedCount}{" " + ui("selected option(s) from other cards.")}</div>
            )}
            {!showHoverHint && visibleOptions.length === 0 && (
              <div
                className={cn(
                  "decision-empty-note text-[12px] italic",
                  stripLayout ? "px-2 py-1 whitespace-nowrap" : "px-2.5 py-2",
                )}
              >{ui("No legal choices.")}</div>
            )}
          </div>
        </div>
      </div>
      {inlineSubmit && (
        <div className={cn("w-full shrink-0", stripLayout ? "pt-0" : "pt-1")}>
          <Button
            variant="ghost"
            size="sm"
            className={cn(
              "decision-neon-button decision-submit-button h-6 rounded-none px-2 text-[13px] font-semibold uppercase",
              stripLayout ? "w-auto ml-1" : "w-full",
            )}
            disabled={!canSubmit}
            onClick={handleSubmit}
          >
            {ui(submitLabel)}
          </Button>
        </div>
      )}
    </div>
  );
}

function OrderingDecision({
  decision,
  canAct,
  inlineSubmit = true,
  onSubmitActionChange = null,
  hideDescription = false,
  layout = "panel",
}) {
  const ui = useUiText();
  const {
    dispatch,
    state,
    effectOrderingState,
    moveEffectOrderingItem,
    playerAccentOverrides,
  } = useGame();
  const { hoverCard, clearHover } = useHover();
  const stripLayout = layout === "strip";
  const options = decision.options || [];
  const inspectableObjectIds = useMemo(
    () => buildInspectableObjectIdSet(state),
    [state],
  );
  const objectControllerById = useMemo(
    () => buildObjectControllerById(state),
    [state],
  );
  const trivialOrdering = options.length <= 1;
  const effectOrdering = isEffectOrderingDecision(decision);
  const replacementOrdering = isReplacementOrderingDecision(decision);
  const effectOrderingKey = buildEffectOrderingKey(decision);
  // Without a visible stack rail the pending cards have nowhere to render, so
  // the decision lists (and reorders) the triggers itself.
  const effectOrderingOnRail = useEffectOrderingRailVisible(effectOrdering ? effectOrderingKey : null);
  const effectOrderingHintOnly = effectOrdering && effectOrderingOnRail;
  const localOrderingKey = useMemo(
    () =>
      `${decision.description || ""}|${optionsSignature(decision.options || [])}`,
    [decision.description, decision.options],
  );
  const [localOrderState, setLocalOrderState] = useState(() => ({
    key: localOrderingKey,
    order: defaultEffectOrderingOrder(decision),
  }));
  const order = useMemo(() => {
    if (!effectOrdering) {
      if (localOrderState.key === localOrderingKey) {
        return normalizeEffectOrderingOrder(localOrderState.order, decision);
      }
      return defaultEffectOrderingOrder(decision);
    }
    if (effectOrderingState?.key === effectOrderingKey) {
      return normalizeEffectOrderingOrder(
        effectOrderingState.order,
        decision,
      );
    }
    return defaultEffectOrderingOrder(decision);
  }, [
    decision,
    localOrderState,
    localOrderingKey,
    effectOrdering,
    effectOrderingKey,
    effectOrderingState,
  ]);

  const move = (position, direction) => {
    const newPos = position + direction;
    if (newPos < 0 || newPos >= order.length) return;
    if (effectOrdering) {
      moveEffectOrderingItem(position, direction);
      return;
    }
    setLocalOrderState((current) => {
      const next =
        current.key === localOrderingKey
          ? normalizeEffectOrderingOrder(current.order, decision)
          : defaultEffectOrderingOrder(decision);
      [next[position], next[newPos]] = [next[newPos], next[position]];
      return {
        key: localOrderingKey,
        order: next,
      };
    });
  };
  const handleSubmit = useCallback(() => {
    dispatch(
      { type: "select_options", option_indices: effectOrderingOptionIndices(decision, order) },
      replacementOrdering ? "Replacement selected" : "Order submitted",
    );
  }, [decision, dispatch, order, replacementOrdering]);
  const submitAction = useMemo(
    () =>
      trivialOrdering
        ? null
        : {
            label: effectOrderingSubmitLabel(decision),
            disabled: !canAct,
            onSubmit: handleSubmit,
          },
    [canAct, decision, handleSubmit, trivialOrdering],
  );
  useExternalSubmitAction(onSubmitActionChange, submitAction);

  const standardRows = (
    <div
      className={cn(
        stripLayout
          ? "decision-ordering-options-grid"
          : "flex flex-col gap-0.5",
      )}
    >
      {order.map((optIndex, pos) => {
        const opt = options.find((o) => o.index === optIndex);
        if (!opt) return null;
        const hoverObjectId = inspectableHoverObjectId(
          inspectableObjectIds,
          opt.object_id,
        );
        return (
          <div
            key={optIndex}
            className={cn(
              "decision-order-row flex items-center gap-1.5 px-2 py-1 text-[13px] transition-all",
              stripLayout
                ? "decision-option-row decision-option-row--strip decision-ordering-option"
                : "decision-option-row decision-option-row--panel",
            )}
            style={decisionOptionAccentVars(optionAccent(
              state,
              objectControllerById,
              opt,
              playerAccentOverrides,
            ))}
            data-decision-option-object={hoverObjectId ?? undefined}
            onMouseEnter={() => hoverObjectId && hoverCard(hoverObjectId)}
            onMouseLeave={() => hoverObjectId && clearHover()}
          >
            <span className="decision-order-index w-4 shrink-0 text-center text-[11px] font-bold">
              {pos + 1}
            </span>
            <span className="min-w-0 flex-1">
              <SymbolText text={normalizeDecisionText(opt.description)} />
            </span>
            <Button
              variant="ghost"
              size="sm"
              className="decision-order-arrow h-5 w-5 rounded-none p-0 text-[13px]"
              disabled={!canAct || pos === 0}
              onClick={() => move(pos, -1)}
            >
              <ChevronUp className="size-3.5" />
            </Button>
            <Button
              variant="ghost"
              size="sm"
              className="decision-order-arrow h-5 w-5 rounded-none p-0 text-[13px]"
              disabled={!canAct || pos === order.length - 1}
              onClick={() => move(pos, 1)}
            >
              <ChevronDown className="size-3.5" />
            </Button>
          </div>
        );
      })}
    </div>
  );

  const effectOrderingHint = (
    <div
      className={cn(
        "decision-trigger-hint border text-[#e5d6b8]",
        stripLayout ? "min-w-[280px] px-3 py-2" : "px-3 py-2.5",
      )}
    >
      <div className="decision-section-header text-[12px] font-bold uppercase tracking-[0.14em]">{ui(replacementOrdering ? "Replacement effects" : "Order In Stack")}</div>
      <div className="mt-1 text-[13px] leading-snug text-[#e5d6b8]">{ui(replacementOrdering
        ? "Use the arrows to put the replacement you want to apply first at the top, then choose Apply First. Remaining effects are checked again after it applies."
        : "Use the arrows on the stack cards to arrange these triggers. The leftmost arrow moves a trigger closer to the top of the stack.")}</div>
    </div>
  );

  if (effectOrderingHintOnly && stripLayout) {
    return <TriggerMatchingControl canAct={canAct} />;
  }

  if (trivialOrdering && stripLayout) {
    return null;
  }

  return (
    <div
      className={cn(
        stripLayout
          ? "decision-ordering-layout"
          : "flex h-full min-h-0 flex-col gap-1",
      )}
    >
      <TriggerMatchingControl canAct={canAct} />
      {stripLayout ? (
        <>
          {!hideDescription && (
            <div className="decision-ordering-description">
              <Description
                decision={decision}
                hideDescription={hideDescription}
                layout={layout}
              />
            </div>
          )}
          <SectionHeader text={ui(replacementOrdering ? "Replacement order" : effectOrdering ? "Stack Order" : "Order")} />
          {effectOrderingHintOnly ? effectOrderingHint : (
            <div
              className="decision-ordering-options-scroll"
              role="region"
              aria-label={ui("Ordering options")}
              tabIndex={0}
            >
              {standardRows}
            </div>
          )}
        </>
      ) : (
        <ScrollArea className="flex-1 min-h-0">
          <div className="flex flex-col gap-1 pr-1">
            {!hideDescription && (
              <Description
                decision={decision}
                hideDescription={hideDescription}
                layout={layout}
              />
            )}
            <SectionHeader text={ui(replacementOrdering ? "Replacement order" : effectOrdering ? "Stack Order" : "Order")} />
            {effectOrderingHintOnly ? effectOrderingHint : standardRows}
          </div>
        </ScrollArea>
      )}
      {inlineSubmit && !trivialOrdering && (
        <div
          className={cn(
            "shrink-0",
            stripLayout ? "pt-0" : "border-t border-game-line-2/70 pt-1",
          )}
        >
          <SubmitButton canAct={canAct} onClick={handleSubmit}>{ui(effectOrderingSubmitLabel(decision))}</SubmitButton>
        </div>
      )}
    </div>
  );
}

function DistributeDecision({
  decision,
  canAct,
  inlineSubmit = true,
  onSubmitActionChange = null,
  hideDescription = false,
  layout = "panel",
}) {
  const ui = useUiText();
  const { dispatch, setStatus, state, playerAccentOverrides } = useGame();
  const { t } = useI18n();
  const { hoverCard, clearHover } = useHover();
  const stripLayout = layout === "strip";
  const options = decision.options || [];
  const total = Number(decision.max || 0);
  const inspectableObjectIds = useMemo(
    () => buildInspectableObjectIdSet(state),
    [state],
  );
  const objectControllerById = useMemo(
    () => buildObjectControllerById(state),
    [state],
  );
  const [counts, setCounts] = useState(() =>
    Object.fromEntries(options.map((opt) => [opt.index, 0])),
  );

  const assigned = Object.values(counts).reduce((a, b) => a + b, 0);

  const expandOptionCounts = (countsByIndex) => {
    const expanded = [];
    Object.entries(countsByIndex).forEach(([idx, count]) => {
      for (let i = 0; i < Math.max(0, Math.floor(Number(count) || 0)); i++) {
        expanded.push(Number(idx));
      }
    });
    return expanded;
  };
  const canSubmit = canAct && assigned === total;
  const submitLabel = useMemo(() => t("decision.submit", { progress: `${assigned}/${total}` }), [assigned, t, total]);
  const handleSubmit = useCallback(() => {
    if (assigned !== total) {
      setStatus(`Must assign exactly ${total} (currently ${assigned})`, true);
      return;
    }
    dispatch(
      { type: "select_options", option_indices: expandOptionCounts(counts) },
      "Distribution submitted",
    );
  }, [assigned, total, setStatus, dispatch, counts]);
  const submitAction = useMemo(
    () => ({
      label: submitLabel,
      disabled: !canSubmit,
      onSubmit: handleSubmit,
    }),
    [submitLabel, canSubmit, handleSubmit],
  );
  useExternalSubmitAction(onSubmitActionChange, submitAction);

  const rows = (
    <div
      className={cn(
        stripLayout
          ? "decision-allocation-rows flex min-w-0 flex-col gap-1 px-1 py-1"
          : "flex flex-col gap-0.5",
      )}
    >
      {options.map((opt) => {
        const hoverObjectId = inspectableHoverObjectId(
          inspectableObjectIds,
          opt.object_id,
        );
        return (
          <label
            key={opt.index}
            className={cn(
              "decision-field-row flex items-center gap-2 px-2 py-1 text-[13px] transition-all",
              stripLayout
                ? "decision-option-row decision-option-row--panel w-full min-w-0"
                : "decision-option-row decision-option-row--panel",
            )}
            style={decisionOptionAccentVars(optionAccent(
              state,
              objectControllerById,
              opt,
              playerAccentOverrides,
            ))}
            data-decision-option-object={hoverObjectId ?? undefined}
            onMouseEnter={() => hoverObjectId && hoverCard(hoverObjectId)}
            onMouseLeave={() => hoverObjectId && clearHover()}
          >
            <span className="flex-1 min-w-0">
              <SymbolText text={normalizeDecisionText(opt.description)} />
            </span>
            <Input
              type="number"
              className="decision-inline-input h-6 w-16 text-[13px] bg-transparent text-center"
              min={0}
              max={Number(opt.max_count ?? total)}
              value={counts[opt.index] || 0}
              onChange={(e) =>
                setCounts((prev) => ({
                  ...prev,
                  [opt.index]: Number(e.target.value) || 0,
                }))
              }
              disabled={!canAct || opt.legal === false}
            />
          </label>
        );
      })}
    </div>
  );

  return (
    <div
      className={cn(
        "flex h-full min-h-0 flex-col gap-1",
        stripLayout && "min-w-0",
      )}
    >
      {stripLayout ? (
        <div className="decision-allocation-scroll min-w-0 overflow-x-hidden overflow-y-auto">
          <div className="decision-allocation-content flex w-full min-w-0 flex-col items-stretch gap-1.5">
            {!hideDescription && (
              <div className="shrink-0 px-1">
                <Description
                  decision={decision}
                  hideDescription={hideDescription}
                  layout={layout}
                />
              </div>
            )}
            <SectionHeader text={`Distribute ${total} total`} />
            {rows}
          </div>
        </div>
      ) : (
        <ScrollArea className="flex-1 min-h-0">
          <div className="flex flex-col gap-1 pr-1">
            {!hideDescription && (
              <Description
                decision={decision}
                hideDescription={hideDescription}
                layout={layout}
              />
            )}
            <SectionHeader text={`Distribute ${total} total`} />
            {rows}
          </div>
        </ScrollArea>
      )}
      {inlineSubmit && (
        <div
          className={cn(
            "shrink-0",
            stripLayout ? "pt-0" : "border-t border-game-line-2/70 pt-1",
          )}
        >
          <SubmitButton
            canAct={canAct}
            disabled={assigned !== total}
            onClick={handleSubmit}
          >
            {ui(submitLabel)}
          </SubmitButton>
        </div>
      )}
    </div>
  );
}

function CountersDecision({
  decision,
  canAct,
  inlineSubmit = true,
  onSubmitActionChange = null,
  hideDescription = false,
  layout = "panel",
}) {
  const ui = useUiText();
  const { dispatch, state, playerAccentOverrides } = useGame();
  const { hoverCard, clearHover } = useHover();
  const stripLayout = layout === "strip";
  const options = decision.options || [];
  const maxTotal = Number(decision.max || 0);
  const inspectableObjectIds = useMemo(
    () => buildInspectableObjectIdSet(state),
    [state],
  );
  const objectControllerById = useMemo(
    () => buildObjectControllerById(state),
    [state],
  );
  const [counts, setCounts] = useState(() =>
    Object.fromEntries(options.map((opt) => [opt.index, 0])),
  );

  const total = Object.values(counts).reduce((a, b) => a + b, 0);

  const expandOptionCounts = (countsByIndex) => {
    const expanded = [];
    Object.entries(countsByIndex).forEach(([idx, count]) => {
      for (let i = 0; i < Math.max(0, Math.floor(Number(count) || 0)); i++) {
        expanded.push(Number(idx));
      }
    });
    return expanded;
  };
  const canSubmit = canAct && total <= maxTotal;
  const submitLabel = `Submit Counters (${total}/${maxTotal})`;
  const handleSubmit = useCallback(() => {
    dispatch(
      { type: "select_options", option_indices: expandOptionCounts(counts) },
      "Counter choice submitted",
    );
  }, [dispatch, counts]);
  const submitAction = useMemo(
    () => ({
      label: submitLabel,
      disabled: !canSubmit,
      onSubmit: handleSubmit,
    }),
    [submitLabel, canSubmit, handleSubmit],
  );
  useExternalSubmitAction(onSubmitActionChange, submitAction);

  const rows = (
    <div
      className={cn(
        stripLayout
          ? "decision-allocation-rows flex min-w-0 flex-col gap-1 px-1 py-1"
          : "flex flex-col gap-0.5",
      )}
    >
      {options.map((opt) => {
        const hoverObjectId = inspectableHoverObjectId(
          inspectableObjectIds,
          opt.object_id,
        );
        return (
          <label
            key={opt.index}
            className={cn(
              "decision-field-row flex items-center gap-2 px-2 py-1 text-[13px] transition-all",
              stripLayout
                ? "decision-option-row decision-option-row--panel w-full min-w-0"
                : "decision-option-row decision-option-row--panel",
            )}
            style={decisionOptionAccentVars(optionAccent(
              state,
              objectControllerById,
              opt,
              playerAccentOverrides,
            ))}
            data-decision-option-object={hoverObjectId ?? undefined}
            onMouseEnter={() => hoverObjectId && hoverCard(hoverObjectId)}
            onMouseLeave={() => hoverObjectId && clearHover()}
          >
            <span className="flex-1 min-w-0">
              <SymbolText text={normalizeDecisionText(opt.description)} />
            </span>
            <Input
              type="number"
              className="decision-inline-input h-6 w-16 text-[13px] bg-transparent text-center"
              min={0}
              max={Number(opt.max_count ?? maxTotal)}
              value={counts[opt.index] || 0}
              onChange={(e) =>
                setCounts((prev) => ({
                  ...prev,
                  [opt.index]: Number(e.target.value) || 0,
                }))
              }
              disabled={!canAct || opt.legal === false}
            />
          </label>
        );
      })}
    </div>
  );

  return (
    <div
      className={cn(
        "flex h-full min-h-0 flex-col gap-1",
        stripLayout && "min-w-0",
      )}
    >
      {stripLayout ? (
        <div className="decision-allocation-scroll min-w-0 overflow-x-hidden overflow-y-auto">
          <div className="decision-allocation-content flex w-full min-w-0 flex-col items-stretch gap-1.5">
            {!hideDescription && (
              <div className="shrink-0 px-1">
                <Description
                  decision={decision}
                  hideDescription={hideDescription}
                  layout={layout}
                />
              </div>
            )}
            <SectionHeader text={ui("Counters")} />
            {rows}
          </div>
        </div>
      ) : (
        <ScrollArea className="flex-1 min-h-0">
          <div className="flex flex-col gap-1 pr-1">
            {!hideDescription && (
              <Description
                decision={decision}
                hideDescription={hideDescription}
                layout={layout}
              />
            )}
            <SectionHeader text={ui("Counters")} />
            {rows}
          </div>
        </ScrollArea>
      )}
      {inlineSubmit && (
        <div
          className={cn(
            "shrink-0",
            stripLayout ? "pt-0" : "border-t border-game-line-2/70 pt-1",
          )}
        >
          <SubmitButton
            canAct={canAct}
            disabled={total > maxTotal}
            onClick={handleSubmit}
          >
            {ui(submitLabel)}
          </SubmitButton>
        </div>
      )}
    </div>
  );
}

function RepeatableDecision({
  decision,
  canAct,
  inlineSubmit = true,
  onSubmitActionChange = null,
  hideDescription = false,
  layout = "panel",
}) {
  const ui = useUiText();
  const { dispatch, state, playerAccentOverrides } = useGame();
  const { t } = useI18n();
  const { hoverCard, clearHover } = useHover();
  const stripLayout = layout === "strip";
  const options = useMemo(() => decision.options || [], [decision.options]);
  const maxTotal = Number(decision.max || 0);
  const min = decision.min || 0;
  const inspectableObjectIds = useMemo(
    () => buildInspectableObjectIdSet(state),
    [state],
  );
  const objectControllerById = useMemo(
    () => buildObjectControllerById(state),
    [state],
  );
  const [counts, setCounts] = useState(() =>
    Object.fromEntries(options.map((opt) => [opt.index, 0])),
  );

  const total = Object.values(counts).reduce((a, b) => a + b, 0);

  const expandOptionCounts = (countsByIndex) => {
    const expanded = [];
    Object.entries(countsByIndex).forEach(([idx, count]) => {
      for (let i = 0; i < Math.max(0, Math.floor(Number(count) || 0)); i++) {
        expanded.push(Number(idx));
      }
    });
    return expanded;
  };
  const canSubmit = canAct && total >= min && total <= maxTotal;
  const submitLabel = useMemo(() => t("decision.submit", { progress: total }), [t, total]);
  const handleSubmit = useCallback(() => {
    dispatch(
      { type: "select_options", option_indices: expandOptionCounts(counts) },
      `Selected ${total} option(s)`,
    );
  }, [dispatch, counts, total]);
  const submitAction = useMemo(
    () => ({
      label: submitLabel,
      disabled: !canSubmit,
      onSubmit: handleSubmit,
    }),
    [submitLabel, canSubmit, handleSubmit],
  );
  useExternalSubmitAction(onSubmitActionChange, submitAction);

  const rows = (
    <div
      className={cn(
        stripLayout
          ? "decision-repeatable-rows flex min-w-0 flex-col gap-1 px-1 py-1"
          : "flex flex-col gap-0.5",
      )}
    >
      {options.map((opt) => {
        const hoverObjectId = inspectableHoverObjectId(
          inspectableObjectIds,
          opt.object_id,
        );
        return (
          <label
            key={opt.index}
            className={cn(
              "decision-field-row flex items-center gap-2 px-2 py-1 text-[13px] transition-all",
              stripLayout
                ? "decision-option-row decision-option-row--panel w-full min-w-0"
                : "decision-option-row decision-option-row--panel",
            )}
            style={decisionOptionAccentVars(optionAccent(
              state,
              objectControllerById,
              opt,
              playerAccentOverrides,
            ))}
            data-decision-option-object={hoverObjectId ?? undefined}
            onMouseEnter={() => hoverObjectId && hoverCard(hoverObjectId)}
            onMouseLeave={() => hoverObjectId && clearHover()}
          >
            <span className="flex-1 min-w-0">
              <SymbolText text={normalizeDecisionText(opt.description)} />
            </span>
            <Input
              type="number"
              className="decision-inline-input h-6 w-16 text-[13px] bg-transparent text-center"
              min={0}
              max={Number(opt.max_count ?? maxTotal)}
              value={counts[opt.index] || 0}
              onChange={(e) =>
                setCounts((prev) => ({
                  ...prev,
                  [opt.index]: Number(e.target.value) || 0,
                }))
              }
              disabled={!canAct || opt.legal === false}
            />
          </label>
        );
      })}
    </div>
  );

  return (
    <div
      className={cn(
        "flex h-full min-h-0 flex-col gap-1",
        stripLayout && "min-w-0",
      )}
    >
      {stripLayout ? (
        <div className="decision-repeatable-scroll min-w-0 overflow-x-hidden overflow-y-auto">
          <div className="decision-repeatable-content flex w-full min-w-0 flex-col items-stretch gap-1.5">
            {!hideDescription && (
              <div className="shrink-0 px-1">
                <Description
                  decision={decision}
                  hideDescription={hideDescription}
                  layout={layout}
                />
              </div>
            )}
            <SectionHeader text={`Select ${min === maxTotal ? min : `${min}-${maxTotal}`}`} />
            {rows}
          </div>
        </div>
      ) : (
        <ScrollArea className="flex-1 min-h-0">
          <div className="flex flex-col gap-1 pr-1">
            {!hideDescription && (
              <Description
                decision={decision}
                hideDescription={hideDescription}
                layout={layout}
              />
            )}
            <SectionHeader text={`Select ${min === maxTotal ? min : `${min}-${maxTotal}`}`} />
            {rows}
          </div>
        </ScrollArea>
      )}
      {inlineSubmit && (
        <div
          className={cn(
            "shrink-0",
            stripLayout ? "pt-0" : "border-t border-game-line-2/70 pt-1",
          )}
        >
          <SubmitButton
            canAct={canAct}
            disabled={total < min || total > maxTotal}
            onClick={handleSubmit}
          >
            {ui(submitLabel)}
          </SubmitButton>
        </div>
      )}
    </div>
  );
}
