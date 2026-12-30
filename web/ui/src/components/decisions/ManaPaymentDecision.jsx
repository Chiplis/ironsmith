import { observeLayout } from "@/lib/observe-layout";
import { createPortal } from "react-dom";
import useUiText from "@/i18n/useUiText";
import { useI18n } from "@/i18n/I18nContext";
import { currentPriorityPhaseLabel } from "@/lib/constants";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { AlertTriangle, ChevronDown, LoaderCircle, RotateCcw, SlidersHorizontal } from "lucide-react";
import usePaymentDraft from "@/hooks/usePaymentDraft";
import useDecisionRollout from "@/hooks/useDecisionRollout";
import { useManaPaymentEditor } from "@/context/ManaPaymentEditorContext.shared";
import ActionPopover from "@/components/overlays/ActionPopover";
import { paymentDraftRows, paymentSourceOptions, sourceChoiceKey } from "@/lib/payment-draft";
import { useGame } from "@/context/GameContext";
import { useHover } from "@/context/HoverContext";
import { Button } from "@/components/ui/button";
import { Popover, PopoverTrigger, PopoverContent } from "@/components/ui/popover";
import { paymentPipRows, paymentOptionsForPip } from "@/lib/payment-pip-rows";
import { ManaSymbol } from "@/lib/mana-symbols";
import { cn } from "@/lib/utils";

const POOL_SYMBOLS = [
  ["white", "W"],
  ["blue", "U"],
  ["black", "B"],
  ["red", "R"],
  ["green", "G"],
  ["colorless", "C"],
];

function poolEntries(pool) {
  return POOL_SYMBOLS
    .map(([key, symbol]) => ({ symbol, amount: Number(pool?.[key] || 0) }))
    .filter((entry) => entry.amount > 0);
}

function PoolSummary({ label, pool }) {
  const ui = useUiText();
  const entries = poolEntries(pool);
  return (
    <div className="mana-plan-pool">
      <span className="mana-plan-label">{label}</span>
      <span className="flex min-h-6 items-center gap-1">
        {entries.length ? entries.map(({ symbol, amount }) => (
          <span key={symbol} className="inline-flex items-center gap-0.5 text-xs font-semibold">
            <ManaSymbol sym={symbol} size={17} />
            {amount > 1 ? <span>×{amount}</span> : null}
          </span>
        )) : <span className="text-xs opacity-60">{ui("Empty")}</span>}
      </span>
    </div>
  );
}

function warningText(value) {
  const text = String(value || "");
  if (text.startsWith("UsesPreservedSource")) return "This plan uses a source marked Preserve.";
  if (text.startsWith("ProducesExcessMana")) return "This plan leaves mana floating after payment.";
  if (text.startsWith("PaysLife")) return "This plan pays life.";
  return text.replace(/([a-z])([A-Z])/g, "$1 $2");
}

function sourceActionLabel(source) {
  if (source.payment_kind === "convoke") return "Tap for convoke";
  if (source.payment_kind === "improvise") return "Tap for improvise";
  if (source.payment_kind === "waterbend") return "Tap for waterbend";
  if (source.payment_kind === "delve") return "Exile for delve";
  return "";
}

function PaymentCardName({ objectId, onInspect, children, className = "" }) {
  const ui = useUiText();
  const label = <span>{children}</span>;
  if (objectId == null || typeof onInspect !== "function") {
    return <span className={cn("block min-w-0 max-w-full whitespace-normal break-words", className)}>{ui(label)}</span>;
  }
  return (
    <button
      type="button"
      className={cn("decision-card-name-trigger block min-w-0 max-w-full whitespace-normal break-words text-left", className)}
      data-inspector-object-id={String(objectId)}
      aria-label={ui("Inspect {0}", { 0: String(children || "card") })}
      onPointerDown={(event) => {
        event.stopPropagation();
      }}
      onPointerUp={(event) => {
        if (event.button !== 0) return;
        event.stopPropagation();
        onInspect(objectId, event.currentTarget);
      }}
      onClick={(event) => {
        event.stopPropagation();
        if (event.detail !== 0) return;
        onInspect(objectId, event.currentTarget);
      }}
    >
      {ui(label)}
    </button>
  );
}

// A press here cancels the payment: open table, not a card, a control, a menu
// or the payment's own surfaces.
const PAYMENT_DEAD_ZONE_EXCLUSIONS = [
  "[data-action-popover]", "[data-object-id]", ".zone-viewer", "[data-card-inspector]", ".ironsmith-inspector-shell",
  "button", "input", "label", "a", "select", "textarea", "[role='button']", "[role='dialog']", "[role='alertdialog']",
  "[role='menu']", "[role='listbox']", "[data-radix-popper-content-wrapper]",
  ".desktop-mana-payment", ".mana-payment-editor", ".desktop-payment-actions", ".battlefield-human-action-dock", ".tutorial-card",
].join(", ");

function isPaymentDeadZone(target) {
  if (!(target instanceof Element)) return false;
  if (!target.closest("[data-workspace-shell], .table-shell")) return false;
  return !target.closest(PAYMENT_DEAD_ZONE_EXCLUSIONS);
}

function sameRect(a, b) {
  return a && b && a.left === b.left && a.top === b.top && a.width === b.width && a.height === b.height;
}

function outputText(source) {
  // Stacked multipliers can project astronomically many units; count those.
  const mana = poolEntries(source.expected_mana)
    .map(({ symbol, amount }) => (amount > 16 ? `{${symbol}}×${amount}` : `{${symbol}}`.repeat(amount)))
    .join("");
  return mana || sourceActionLabel(source);
}

export default function ManaPaymentDecision({ decision, canAct, inlineSubmit = true, onSubmitActionChange = null, quickControls = null, footerHost = undefined, actionsHost = null }) {
  const ui = useUiText();
  const { t } = useI18n();
  const { state, dispatch, dispatchInBackground, cancelBackgroundDispatch, cancelDecision, requestResolveAfterPayment, priorityPolicy } = useGame();
  const { setPreviewLinkedObjects, clearPreviewLinkedObjects, showAnchoredCardPreview } = useHover();
  const payment = state?.mana_payment || null;
  const rolloutRef = useDecisionRollout(`${decision?.source_id ?? ''}|${Boolean(payment)}`, true);
  const sharedEditor = useManaPaymentEditor();
  const localEditor = usePaymentDraft({ payment, dispatch, cancelBackgroundDispatch, enabled: !sharedEditor });
  const editor = sharedEditor || localEditor;
  const { draft, dirty, confirming } = editor;
  const [menuState, setMenu] = useState(null);
  const menu = menuState?.planId === payment?.plan_id ? menuState : null;
  const closeMenu = useCallback(() => setMenu(null), []);
  const optimizationKeyRef = useRef('');
  const sources = useMemo(() => paymentDraftRows(payment, draft), [payment, draft]);
  const rows = useMemo(() => paymentPipRows(payment, draft), [payment, draft]);
  useEffect(() => {
    setPreviewLinkedObjects(sources.map(source => source.source_id));
    return () => clearPreviewLinkedObjects();
  }, [sources, clearPreviewLinkedObjects, setPreviewLinkedObjects]);
  useEffect(() => {
    if (editor.edited || confirming || !canAct || !payment || payment.planning_complete || !dispatchInBackground) return;
    const key = `${payment.request_hash}:${payment.plan_id}`;
    if (optimizationKeyRef.current === key) return;
    optimizationKeyRef.current = key;
    dispatchInBackground();
  }, [editor.edited, confirming, canAct, dispatchInBackground, payment]);
  // Confirmation always waits for the authoritative acknowledgement of edits.
  const payDisabled = !canAct || !payment || payment.can_confirm !== true || dirty || confirming;
  // Pay passes priority through the stack once the paid spell or ability is
  // on it; Pay & hold keeps priority there instead.
  const sourceId = decision?.source_id;
  const pay = useCallback(() => {
    requestResolveAfterPayment?.(sourceId);
    editor.confirm();
  }, [editor, requestResolveAfterPayment, sourceId]);
  const payAndHold = useCallback(() => {
    priorityPolicy?.holdNextPriority(state);
    editor.confirm();
  }, [editor, priorityPolicy, state]);
  const submitAction = useMemo(() => ({ label: 'Pay', disabled: payDisabled, onSubmit: () => pay(), onSubmitEvent: pay }), [payDisabled, pay]);
  useEffect(() => { onSubmitActionChange?.(submitAction); return () => onSubmitActionChange?.(null); }, [onSubmitActionChange, submitAction]);
  const canCancel = canAct && !confirming && state?.cancelable !== false;
  const cancel = useCallback(() => { closeMenu(); cancelBackgroundDispatch?.(); cancelDecision({ waitForPaymentReady: true }); }, [closeMenu, cancelBackgroundDispatch, cancelDecision]);
  // Pay and Pay & hold are a speech-bubble menu, like alternative ways to
  // cast; it hangs over the spot the payment's footer holds.
  const payMenu = inlineSubmit;
  const [payAnchor, setPayAnchor] = useState(null);
  const [payAnchorRect, setPayAnchorRect] = useState(null);
  // Follow the rollout, then sleep between position checks.
  useLayoutEffect(() => {
    if (!payAnchor) return undefined;
    let previous;
    return observeLayout(() => {
      const box = payAnchor.getBoundingClientRect();
      if (sameRect(previous, box)) return false;
      previous = { left: box.left, top: box.top, right: box.right, bottom: box.bottom, width: box.width, height: box.height };
      setPayAnchorRect(previous);
      return true;
    }, ["transitionrun", "animationstart"]);
  }, [payAnchor]);
  const payActions = useMemo(() => [
    { kind: 'pay', label: ui('Pay'), spacePrimary: true, disabled: payDisabled },
    { kind: 'pay-hold', label: ui('Pay & hold'), disabled: payDisabled },
  ], [payDisabled, ui]);
  const pickPayAction = useCallback(action => (action.kind === 'pay-hold' ? payAndHold() : pay()), [pay, payAndHold]);
  // Desktop: Pay, Pay & hold and Cancel stand in a window on the middle strip,
  // right of the pips, over the stops legend, instead of a menu over the dock.
  const stripActions = Boolean(payMenu && actionsHost);
  const payButtonsDisabled = !canAct || confirming;
  useEffect(() => {
    if (!stripActions) return undefined;
    // 1 and 2 pick Pay and Pay & hold, as they did in the menu.
    const onKeyDown = event => {
      if (event.defaultPrevented || event.isComposing || event.repeat
        || event.ctrlKey || event.altKey || event.metaKey || event.shiftKey
        || (event.key !== '1' && event.key !== '2')
        || event.target?.closest?.('input, textarea, select, [contenteditable]:not([contenteditable="false"])')) return;
      event.preventDefault();
      event.stopPropagation();
      if (payButtonsDisabled || payDisabled) return;
      if (event.key === '1') pay(); else payAndHold();
    };
    document.addEventListener('keydown', onKeyDown, true);
    return () => document.removeEventListener('keydown', onKeyDown, true);
  }, [stripActions, payButtonsDisabled, payDisabled, pay, payAndHold]);
  // With no Cancel button, a press on open table or Escape cancels instead.
  const cancelRef = useRef(null);
  // An open source menu takes the first press or Escape for itself.
  // The cue Cancel's button used to give.
  const activeCancel = useMemo(() => (canCancel && !menu
    ? () => { window.dispatchEvent(new Event('ironsmith:ui-cancel')); cancel(); }
    : null), [canCancel, menu, cancel]);
  useEffect(() => { cancelRef.current = activeCancel; }, [activeCancel]);
  useEffect(() => {
    if (!payMenu) return undefined;
    const onPointerDown = event => {
      if (event.button !== 0 || !cancelRef.current || !isPaymentDeadZone(event.target)) return;
      cancelRef.current();
    };
    const onKeyDown = event => {
      if (event.key !== 'Escape' || event.defaultPrevented || !cancelRef.current) return;
      // Another dialog takes Escape for itself first.
      if ([...document.querySelectorAll('[role="dialog"], [role="alertdialog"], dialog[open]')].some(element => element.getClientRects().length > 0)) return;
      event.preventDefault();
      cancelRef.current();
    };
    document.addEventListener('pointerdown', onPointerDown, true);
    document.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('pointerdown', onPointerDown, true);
      document.removeEventListener('keydown', onKeyDown);
    };
  }, [payMenu]);
  const pickAction = action => {
    closeMenu();
    if (action.operation === 'activate') editor.activate(action);
    else if (action.operation === 'preserve') editor.preserve(action.source_id);
    else if (action.operation === 'unpin') editor.unpin(action.source_id);
    else if (action.operation === 'current') return;
    else if (action.operation === 'life') editor.selectPip({ payment_kind: 'life', pip_id: menu.row.pip_id }, menu.row, rows);
    else editor.selectPip(action, menu.row, rows);
  };
  const openSourceMenu = (event, row) => {
    const choices = paymentOptionsForPip(payment, draft, row, rows);
    const source = row.source;
    const currentKey = source && sourceChoiceKey(source);
    const actions = choices.map(option => {
      const selected = currentKey === sourceChoiceKey(option);
      return { ...option, object_id: option.source_id, selected, operation: selected ? 'current' : undefined, label: `${option.source_name}: ${ui(outputText(option))}` };
    });
    // The reviewed current choice remains visible even while options refresh.
    if (source && !actions.some(action => action.selected)) actions.unshift({ ...source, object_id: source.source_id, selected: true, operation: 'current', label: `${source.source_name}: ${ui(outputText(source))}` });
    if (row.kind === 'pool') actions.unshift({ operation: 'current', selected: true, label: ui('Floating mana') });
    const life = payment.life_options?.find(option => option.pip_id === row.pip_id);
    if (life) actions.push({ operation: row.kind === 'life' ? 'current' : 'life', selected: row.kind === 'life', label: ui('Pay {0} life', { 0: life.life }) });
    // An ability represented by a planner option needs no separate activation.
    // Only abilities requiring unresolved choices use the explicit flow.
    if (payment.activation_options_complete !== false && !payment.activation_options_error) {
      for (const ability of payment.mana_abilities || []) {
        if (!(payment.activation_options || []).some(option => String(option.source_id) === String(ability.source_id) && option.ability_index === ability.ability_index)) {
          actions.push({ ...ability, object_id: ability.source_id, operation: 'activate', disabled: dirty || confirming, label: `${ui('Activate now')} ${ability.source_name}: ${ability.label}` });
        }
      }
    }
    setMenu({ anchor: event.currentTarget.querySelector?.('.mana-payment-source-picker') ?? event.currentTarget, row, actions, mode: 'sources', planId: payment.plan_id });
  };
  // On the strip the whole chip is the dropdown's handle, not just its arrow:
  // a click anywhere on it opens the menu, or closes the one it has open.
  const toggleChipMenu = (event, row) => {
    if (footerHost === undefined || !canAct || confirming) return;
    event.preventDefault();
    event.stopPropagation();
    if (menu?.row?.pip_id === row.pip_id) setMenu(null);
    else openSourceMenu(event, row);
  };
  const openAdvancedMenu = event => {
    const preferenceSources = [...new Map([...paymentSourceOptions(payment), ...sources].map(source => [String(source.source_id), source])).values()];
    const actions = preferenceSources.map(source => ({ source_id: source.source_id, object_id: source.source_id, operation: 'preserve', selected: draft.preserved_source_ids.includes(String(source.source_id)), label: ui('Prefer to save {0}', { 0: source.source_name || source.source_id }) }));
    for (const source of preferenceSources.filter(source => sources.some(step => String(step.source_id) === String(source.source_id) && step.pinned))) {
      actions.push({ source_id: source.source_id, object_id: source.source_id, operation: 'unpin', label: ui('Let the planner choose for {0}', { 0: source.source_name || source.source_id }) });
    }
    setMenu({ anchor: event.currentTarget, actions, mode: 'advanced', planId: payment.plan_id });
  };
  if (!payment) return <div className="p-3 text-sm italic opacity-70">{ui('Preparing a mana payment plan…')}</div>;
  const warnings = [...new Set([
    payment.life_to_pay > 0 ? ui('Pay {0} life.', { 0: payment.life_to_pay }) : '',
    ...sources.filter(source => source.payment_kind === 'delve').map(source => ui('Exile {0} for delve.', { 0: source.source_name })),
    ...(payment.warnings || []).filter(warning => !String(warning).startsWith('PaysLife') && !String(warning).startsWith('UsesNonUndoSafeSource')).map(warningText),
  ].filter(Boolean))];
  const additionalSources = sources.filter(source => !rows.some(row => row.source?.choice_key === source.choice_key && row.source?.occurrence === source.occurrence));
  const hasChoices = editor.edited || draft.required_source_ids.length || draft.required_activations.length || draft.required_alternatives.length || draft.required_life_pips.length || draft.preserved_source_ids.length || draft.excluded_source_ids.some(id => !payment.fixed_excluded_source_ids?.includes(id));
  const busyLabel = dirty ? ui('Updating payment…') : null;
  const costPips = payment.pips || payment.payment_pips || [];
  const canConfigureSources = sources.length > 0 || paymentSourceOptions(payment).length > 0;
  // Styled exactly like Pay, but never the button Space or Enter presses.
  const payAndHoldButton = <Button type="button" variant="ghost" size="sm" className="mana-payment-pay-button mana-payment-pay-hold decision-neon-button decision-main-button decision-submit-button action-strip-submit-button font-bold uppercase" data-shortcut-secondary disabled={payDisabled} title={ui('Pay and keep priority with it on the stack')} onClick={payAndHold}>{ui('Pay & hold')}</Button>;
  const footer = (
    <div className="mana-plan-actions mana-payment-editor-footer">
      {busyLabel && <span className="mana-payment-editor-busy" role="status"><LoaderCircle size={14} className="animate-spin" />{busyLabel}</span>}
      {hasChoices && <Button type="button" variant="ghost" size="sm" className="mana-payment-reset-button" disabled={!canAct || confirming} onClick={editor.reset}><RotateCcw size={13} />{ui('Reset')}</Button>}
      {!payMenu && payAndHoldButton}
      {payMenu ? <div className="mana-payment-menu-row">
        {quickControls}
        {warnings.length > 0 && <Popover><PopoverTrigger asChild><button type="button" className="mana-payment-warning-trigger" aria-label={ui('Payment warnings')}><AlertTriangle size={17} /></button></PopoverTrigger><PopoverContent side="top" aria-label={ui('Payment warnings')} className="mana-payment-warning-details"><ul>{warnings.map((warning, index) => <li key={index}>{ui(warning)}</li>)}</ul></PopoverContent></Popover>}
        {!stripActions && <div ref={setPayAnchor} className="mana-payment-menu-anchor" aria-hidden="true" />}
      </div> : <div className="mana-payment-submit-row">
      <div className="mana-payment-secondary-controls">
        <Button type="button" variant="ghost" size="sm" className="decision-neon-button decision-neon-button--danger decision-cancel-button font-bold uppercase" title={`${ui('Cancel')} (ESC)`} disabled={!canCancel} onClick={cancel}>{ui('Cancel')}</Button>
      </div>
      </div>}
    </div>
  );
  // On the strip: the payment at the left, its chips on the board's center
  // line, and what else it touches in a line under the chips.
  const onStrip = footerHost !== undefined;
  // Long costs take two lines, sooner on a narrow strip (desktop-mana-strip.css).
  const wideLines = rows.length > 6 ? 2 : 1;
  const narrowLines = rows.length > 3 ? 2 : 1;
  const stripLayout = onStrip ? {
    '--pip-lines-wide': wideLines, '--pip-columns-wide': Math.max(1, Math.ceil(rows.length / wideLines)),
    '--pip-lines-narrow': narrowLines, '--pip-columns-narrow': Math.max(1, Math.ceil(rows.length / narrowLines)),
  } : undefined;
  const advancedButton = canConfigureSources && <button type="button" className={cn('mana-payment-source-picker', onStrip && 'mana-payment-advanced')} disabled={!canAct || confirming} aria-label={ui('Advanced payment controls')} aria-expanded={menu?.mode === 'advanced'} onClick={openAdvancedMenu}><SlidersHorizontal size={15} /></button>;
  const notes = <>
    {additionalSources.length > 0 && <div className="mana-payment-additional-sources"><span>{ui('Additional mana sources')}</span>{additionalSources.map(source => <PaymentCardName key={`${source.choice_key}:${source.occurrence}`} objectId={source.source_id} onInspect={showAnchoredCardPreview}>{source.source_name}</PaymentCardName>)}</div>}
    {poolEntries(payment.pool_before).length > 0 && <PoolSummary label={ui("Floating mana")} pool={payment.pool_before} />}
    {poolEntries(payment.pool_after_payment).length > 0 && <PoolSummary label={ui("After payment")} pool={payment.pool_after_payment} />}
    {payment.activation_options_error && <div role="status">{ui('Payment options could not be loaded.')}</div>}
    {payment.activation_options_complete === false && <div role="status">{ui('Loading payment options…')}</div>}
    {editor.error && <div role="alert">{editor.error}</div>}
  </>;
  const title = <h3 className="mana-payment-editor-title"><PaymentCardName objectId={decision?.source_id} onInspect={showAnchoredCardPreview}>{payment.source_name || decision?.subject}</PaymentCardName></h3>;
  return <div ref={rolloutRef} className="mana-payment-editor" style={stripLayout}>
    <div className="mana-payment-editor-header">
      {onStrip ? <div className="desktop-decision-window__titlebar">
        {title}
        <div className="desktop-decision-window__kicker"><span className="desktop-decision-window__phase">{currentPriorityPhaseLabel(state?.phase, state?.step, t)}</span></div>
      </div> : <>
        <div className="mana-payment-editor-heading"><div className="mana-plan-eyebrow">{ui('Mana payment')}</div>{advancedButton}</div>
        {title}
      </>}
      <div className="mana-payment-editor-cost"><span>{ui('Cost to pay')}</span><span className="inline-flex flex-wrap justify-end gap-1">{costPips.map((pip, index) => <ManaSymbol key={index} sym={pip.join('/')} size={23} />)}</span></div>
      {payment.cost_context?.length > 0 && <div className="mana-plan-cost-context">{payment.cost_context.map(context => ui(context)).join(' · ')}</div>}
    </div>
    <div className="mana-payment-editor-scroll">
      <div className="mana-payment-pip-list" aria-label={ui('Payment sources')}>
        {rows.map(row => <div key={row.pip_id} className={cn('mana-payment-pip-row', row.source?.pending && 'is-pending')} data-payment-pip-id={row.pip_id}
          onClickCapture={event => toggleChipMenu(event, row)}>
          <ManaSymbol sym={row.pip.join('/')} size={24} />
          <div className="min-w-0 flex-1">
            {row.source ? <PaymentCardName objectId={row.source.source_id} onInspect={showAnchoredCardPreview} className="mana-payment-source-name">{row.source.source_name || row.source.source_id}</PaymentCardName> : <span className="mana-payment-source-name">{ui(row.kind === 'pool' ? 'Floating mana' : row.kind === 'life' ? '{0} life' : 'Choose a source', { 0: row.allocation?.life || payment.life_options?.find(option => option.pip_id === row.pip_id)?.life })}</span>}
          </div>
          <button type="button" className="mana-payment-source-picker" disabled={!canAct || confirming} aria-expanded={menu?.row?.pip_id === row.pip_id} aria-label={row.source ? ui('Choose payment for {0}', { 0: row.source.source_name || row.source.source_id }) : ui('Choose source for mana pip {0}', { 0: row.pip_id + 1 })} onClick={event => openSourceMenu(event, row)}><ChevronDown size={17} /></button>
        </div>)}
      </div>
      {!onStrip && notes}
    </div>
    {onStrip && advancedButton}
    {onStrip && <div className="mana-payment-notes">{notes}</div>}
    {footerHost === undefined ? footer : footerHost ? createPortal(footer, footerHost) : null}
    {stripActions && createPortal(
      <section className="desktop-payment-actions" data-decision-kind="mana_payment"
        role="group" aria-label={ui('Pay for {0}', { 0: payment.source_name || decision?.subject || ui('this spell') })}>
        <div className="desktop-payment-actions__body">
          <button type="button" className="desktop-payment-action desktop-payment-action--pay" data-space-primary-action
            disabled={payButtonsDisabled || payDisabled} onClick={pay}>
            <span>{ui('Pay')}</span><kbd className="desktop-payment-action__key">1</kbd>
          </button>
          <button type="button" className="desktop-payment-action desktop-payment-action--hold"
            title={ui('Pay and keep priority with it on the stack')}
            disabled={payButtonsDisabled || payDisabled} onClick={payAndHold}>
            <span>{ui('Pay & hold')}</span><kbd className="desktop-payment-action__key">2</kbd>
          </button>
          <button type="button" className="desktop-payment-action desktop-payment-action--cancel decision-cancel-button"
            title={`${ui('Cancel')} (ESC)`} disabled={!canCancel} onClick={activeCancel || cancel}>
            <span>{ui('Cancel')}</span><kbd className="desktop-payment-action__key">{ui('Esc')}</kbd>
          </button>
        </div>
      </section>,
      actionsHost,
    )}
    {payMenu && !stripActions && payAnchorRect && payAnchor?.isConnected && <ActionPopover anchorRect={payAnchorRect} anchorElement={payAnchor}
      actions={payActions} onAction={pickPayAction} onClose={() => {}} variant="game" collapseEquivalentActions={false} previewCards={false}
      numberHotkeys closeOnOutsidePointer={false} closeOnEscape={false} role="group" disabled={!canAct || confirming} ariaLabel={ui('Pay for {0}', { 0: payment.source_name || decision?.subject || ui('this spell') })} />}
    {menu?.anchor.isConnected && <ActionPopover anchorElement={menu.anchor}
      // On the strip a pip's menu drops from its whole chip, and the advanced menu from its button.
      anchorRect={(footerHost !== undefined && menu.anchor.closest('.mana-payment-pip-row') || menu.anchor).getBoundingClientRect()}
      placement={footerHost === undefined ? "bubble" : "dropdown"} dropdownAlign={menu.mode === 'advanced' ? "end" : "start"}
      actions={menu.actions} onAction={pickAction} onClose={closeMenu} variant="game" collapseEquivalentActions={false} previewCards={false} highlightObjects fitViewport focusOnOpen disabled={!canAct || confirming} ariaLabel={ui(menu.mode === 'advanced' ? 'Advanced payment controls' : 'Choose payment source')} />}
  </div>;
}
