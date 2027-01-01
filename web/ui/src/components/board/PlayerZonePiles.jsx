import LibraryStack from "./LibraryStack";
import ZonePileLabel from "./ZonePileLabel";
import PlayerClock from "./PlayerClock";
import ZoneIcon, { LookEyeGlyph } from "./ZoneIcon";
import useUiText from "@/i18n/useUiText";
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { NamedCardPreview } from "@/components/right-rail/FloatingCardPreview";
import { Popover, PopoverTrigger, PopoverContent } from "@/components/ui/popover";
import { useGame } from "@/context/GameContext";
import { useI18n } from "@/i18n/I18nContext";
import { useCastTargeting, useCastZoneHovered } from "@/context/DragContext";
import { useHover } from "@/context/HoverContext";
import ZoneArt from "./ZonePileArt";
import { HIDDEN_CARD_BACK_IMAGE_URL } from "@/lib/scryfall";
import { freshLookInZone, knowsLibraryPositions, lookedZoneCards } from "@/lib/look-pile";
import { samePlayerId } from "@/lib/player-display";
import { isFaceUpZoneCard, pileZonesFor, zonePileCards } from "@/lib/zone-piles";
import { isObjectChosen, requestObjectSelection } from "@/lib/object-selection";
import { useChosenObjectIds } from "@/context/ObjectSelectionContext";
import LobbyChat from "@/components/right-rail/LobbyChat";
import SelectionCheckBadge from "@/components/cards/SelectionCheckBadge";
import { customCardCounterOverrides } from "@/lib/scryfall";
import {
  aggregateCounterEntries,
  buildCounterBadge,
  resolveCardCounters,
} from "@/components/cards/counter-badges";

// How long a zone takes to grow when it starts holding something to pick.
const ZONE_TARGET_GROW_MS = 220;
// Desktop HUD: the local Graveyard/Exile column rises toward the opponent
// piles above it to leave the decision dock more height underneath.
const LOCAL_PILES_MAX_LIFT = 160;
const LOCAL_PILES_CLEARANCE = 20;
export const ZONE_PILES_MOVED_EVENT = "ironsmith:zone-piles-moved";
const LOCAL_MANA_RAILS = "[data-my-zone] .my-zone-mana-rail, .local-player-mana-dock";

// `variant` picks the trigger: "art" shows the top card (the command zone),
// "icon" a zone glyph with its count, and "eye" the cards this perspective
// looked at in `lookZone`. Icon and eye strips open beside their trigger.
function ZonePile({ player, zone, onCardClick, legalTargetObjectIds, cardsOverride, onOpenChange,
  variant = "art", looking = false, fresh = false, count: countOverride = null, onTriggerClick = null }) {
  const beside = variant !== "art";
  const ui = useUiText();
  const { state } = useGame();
  const { t } = useI18n();
  const chosenObjectIds = useChosenObjectIds();
  const { hoveredObjectId, hoveredLinkedObjectIds, hoverCard, clearHover, clearAnchoredCardPreview, showAnchoredCardPreview } = useHover();
  const castIntent = useCastTargeting();
  const castZoneHovered = useCastZoneHovered(player.id ?? player.index, zone);
  const [open, setOpen] = useState(false);
  const [namedPreview, setNamedPreview] = useState(null);
  const closeNamedPreview = useCallback(() => setNamedPreview(null), []);
  useEffect(() => { onOpenChange?.(open); }, [open, onOpenChange]);
  const triggerRef = useRef(null);
  const menuRef = useRef(null);
  const closeTimerRef = useRef(null);
  const pointerInsideRef = useRef(false);
  // Dismissing the overlay exposes the trigger under the same stationary pointer.
  const dismissedRef = useRef(false);
  const changeOpen = (nextOpen) => {
    dismissedRef.current = !nextOpen;
    setOpen(nextOpen);
  };
  const keepOpen = () => {
    pointerInsideRef.current = true;
    clearTimeout(closeTimerRef.current);
    if (!dismissedRef.current) setOpen(true);
  };
  const closeAfterLeave = () => {
    clearTimeout(closeTimerRef.current);
    closeTimerRef.current = setTimeout(() => {
      if (!pointerInsideRef.current) setOpen(false);
    }, 120);
  };
  useEffect(() => () => clearTimeout(closeTimerRef.current), []);
  const [stripBounds, setStripBounds] = useState({ width: 240, cardWidth: 72 });
  useLayoutEffect(() => {
    if (!open) return undefined;
    const trigger = triggerRef.current;
    const battlefield = trigger?.closest(".has-zone-piles") || trigger?.closest(".table-shell");
    if (!battlefield) return undefined;
    const measure = () => {
      const anchor = trigger.getBoundingClientRect();
      const field = battlefield.getBoundingClientRect();
      // Target scaling animates back to normal as the strip opens. Its
      // transformed width must not become a permanent negative popover offset.
      // Strips beside a small trigger take the battlefield's card size instead.
      const fieldCard = battlefield.querySelector(".battlefield-row-card");
      const cardWidth = beside ? Math.max(52, Math.min(80, fieldCard?.offsetWidth || 64)) : anchor.width;
      const right = beside ? anchor.left - 6 : anchor.right;
      setStripBounds({ width: Math.max(0, (right - Math.max(field.left, 8)) + 6), cardWidth });
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(battlefield);
    observer.observe(trigger);
    window.addEventListener("resize", measure);
    return () => { observer.disconnect(); window.removeEventListener("resize", measure); };
  }, [open, zone, beside]);
  const cards = cardsOverride ?? zonePileCards(player, zone);
  // The inspector and its portaled glossary are part of this pile's surface.
  const isPreviewTarget = (target) => {
    if (!(target instanceof Element)) return false;
    const preview = [...document.querySelectorAll('[data-card-hover-preview="true"][data-visible="true"]')]
      .find(element => cards.some(card => String(card.id) === element.dataset.previewObjectId));
    if (!preview || !cards.some(card => String(card.id) === preview.dataset.previewObjectId)) return false;
    if (preview.contains(target)) return true;
    const tooltip = target.closest('[data-ui-layer="tooltip"]');
    return Boolean(tooltip?.id && Array.from(preview.querySelectorAll('[aria-controls]'))
      .some(trigger => trigger.getAttribute("aria-controls") === tooltip.id));
  };
  useEffect(() => {
    if (!open) return undefined;
    const trackPointer = (event) => {
      const inside = Boolean(menuRef.current?.contains(event.target)
        || triggerRef.current?.contains(event.target) || isPreviewTarget(event.target));
      if (inside) {
        pointerInsideRef.current = true;
        clearTimeout(closeTimerRef.current);
      } else if (pointerInsideRef.current) {
        pointerInsideRef.current = false;
        closeAfterLeave();
      }
    };
    document.addEventListener("pointerover", trackPointer);
    return () => document.removeEventListener("pointerover", trackPointer);
  });
  // A library strip holds the cards this perspective knows are in there, in
  // library order: deepest first, so the top card ends the strip beside the
  // deck.
  const ordered = zone === "library";
  const topCard = ordered ? cards[0] : cards.find(isFaceUpZoneCard) || cards[0];
  const remainingCards = cards.filter((card) => card !== topCard);
  if (ordered) remainingCards.reverse();
  const label = zone === "library" ? "Deck" : zone === "command" ? "Command"
    : t(zone === "graveyard" ? "zone.graveyardFull" : "zone.exileFull");
  const count = countOverride ?? (zone === "graveyard" ? (player.graveyard_size ?? cards.length) : cards.length);
  const decision = state?.decision?.kind === "targets" ? state.decision
    : castIntent?.targetDecision || state?.decision;
  const choosingTarget = decision?.kind === "targets";
  const choosingObject = decision?.kind === "select_objects";
  const choosingOption = decision?.kind === "select_options";
  const canChoose = samePlayerId(decision?.player, state?.perspective);
  const isLegal = (card) => choosingObject
    ? (decision.candidates || []).some((candidate) => String(candidate.id) === String(card.id) && candidate.legal !== false)
    : legalTargetObjectIds?.has(Number(card.id)) || (decision?.requirements || []).some((req) =>
      (req.legal_targets || []).some((target) => target.kind === "object" && String(target.object) === String(card.id))
    );
  const hasLegalCards = canChoose && (choosingTarget || choosingObject) && cards.some(isLegal);
  const hoverOpensZone = Boolean(castIntent && hasLegalCards && castZoneHovered);
  useEffect(() => {
    if (!hoverOpensZone) return undefined;
    const timer = setTimeout(() => setOpen(true), 160);
    return () => clearTimeout(timer);
  }, [hoverOpensZone]);
  // Stack target hovers may open their linked zones. Decision choices instead
  // preview their card on the collapsed pile without moving the options.
  const isStackTargeted = (card) => card != null && hoveredLinkedObjectIds.has(String(card.id));
  // The card a hover elsewhere stands for -- a dies trigger on the stack whose
  // source is already in here -- is marked the way an aimed-at card is. A card
  // the pointer is on itself is not: growing it would move it out from under
  // the pointer that opened it.
  const [rowHoveredId, setRowHoveredId] = useState(null);
  const isHoverSource = (card) => card != null
    && hoveredObjectId != null
    && String(card.id) === String(hoveredObjectId)
    && String(rowHoveredId) !== String(card.id);
  const optionHoveredCard = canChoose && (choosingOption || choosingObject || choosingTarget)
    ? cards.find(card => isHoverSource(card) && isFaceUpZoneCard(card)) : null;
  const holdsHoveredCard = !optionHoveredCard && ((hoveredObjectId != null
    && cards.some((card) => String(card?.id) === String(hoveredObjectId)))
    || cards.some(isStackTargeted));
  const openedByHoverRef = useRef(false);
  useEffect(() => {
    if (holdsHoveredCard) {
      openedByHoverRef.current = true;
      const timer = setTimeout(() => setOpen(true), 160);
      return () => clearTimeout(timer);
    }
    if (!openedByHoverRef.current) return undefined;
    openedByHoverRef.current = false;
    const timer = setTimeout(() => {
      if (!pointerInsideRef.current) setOpen(false);
    }, 160);
    return () => clearTimeout(timer);
  }, [holdsHoveredCard]);
  // The strip scrolls sideways; a target deep in a long graveyard would open
  // out of view, so once the strip is up it is scrolled to the marked card.
  const stackTargetKey = cards.filter((card) => isStackTargeted(card) || isHoverSource(card)).map((card) => card.id).join("|");
  useEffect(() => {
    if (!open || !stackTargetKey) return undefined;
    const frame = requestAnimationFrame(() => {
      menuRef.current?.querySelector('.zone-pile-card-list [data-stack-target="true"], .zone-pile-card-list [data-hover-source="true"]')
        ?.scrollIntoView({ block: "nearest", inline: "nearest" });
    });
    return () => cancelAnimationFrame(frame);
  }, [open, stackTargetKey]);
  useEffect(() => {
    const openTargetZone = (event) => {
      if (event.detail?.zone === zone && String(event.detail?.playerId) === String(player.id ?? player.index)) setOpen(true);
    };
    window.addEventListener("ironsmith:open-target-zone", openTargetZone);
    return () => window.removeEventListener("ironsmith:open-target-zone", openTargetZone);
  }, [player.id, player.index, zone]);

  // A card chosen inside a closed pile is otherwise invisible: the pile shows
  // its most recent looked-at deck choice (or the normal top card). It wears the same check,
  // and clicking it unchooses that card without opening the strip. Once the
  // strip is open the cards carry their own checks, so this one steps aside.
  const latestChosenCard = zone === "library" && choosingObject
    ? chosenObjectIds.slice().reverse()
      .map((id) => cards.find((card) => String(card.id) === String(id)))
      .find(Boolean)
    : null;
  const collapsedCard = optionHoveredCard || latestChosenCard || topCard;
  const chosenInPile = !open && choosingObject
    ? latestChosenCard || cards.find((card) => isObjectChosen(chosenObjectIds, card.id))
    : null;

  const cardHoverLabel = (card) => {
    const name = String(card?.name || ui("Face-down card"));
    if (!isFaceUpZoneCard(card)) return name;
    const counters = aggregateCounterEntries(
      customCardCounterOverrides(card.name)
        || resolveCardCounters(card?.counters, card?.counter_signature ?? card?.counterSignature)
    )
      .map(buildCounterBadge)
      .filter(Boolean)
      .map((counter) => counter.fullLabel);
    return counters.length > 0 ? `${name}\n${ui("Counters")}:\n${counters.join("\n")}` : name;
  };

  // Rows of a remembered library stand for no object, so they cannot preview.
  const unpreviewable = (card) => card.synthetic || String(card.id).startsWith("look-top-");
  const positionBadge = (card) => card.position != null ? (card.position === 0 ? ui("Top") : card.position + 1)
    : card.position_range ? "?" : card.unknown_position ? "??" : null;

  const renderCard = (card) => {
    const legal = canChoose && isLegal(card);
    const disabled = (choosingTarget || choosingObject) && !legal;
    const chosen = choosingObject && isObjectChosen(chosenObjectIds, card.id);
    const stackTargeted = isStackTargeted(card);
    const hoverSource = isHoverSource(card);
    const hoverLabel = cardHoverLabel(card);
    // A face-up card opens the preview, which names it already; a bare-name
    // native tooltip would sit on top of that preview.
    const previews = isFaceUpZoneCard(card) && !unpreviewable(card);
    const rowLabel = !ordered ? card.name
      : card.position != null ? ui("{0}, {1} from the top", { 0: card.name, 1: card.position + 1 })
        : card.position_range ? ui("{0}, somewhere from {1} to {2} from the top", {
          0: card.name, 1: card.position_range[0] + 1, 2: card.position_range[1] + 1,
        }) : card.card_back ? ui("Unknown card")
          : card.stack_count > 1 ? ui("{0} ×{1}, positions unknown", { 0: card.name, 1: card.stack_count })
            : card.unknown_position ? ui("{0}, position unknown", { 0: card.name }) : card.name;
    const stacked = ordered && card.stack_count > 1;
    const badge = ordered ? positionBadge(card) : null;
    // The check has to sit outside the row button to stay clickable, so the
    // row gets a wrapper of its own strip width.
    return <span key={card.id} className={`zone-pile-card-slot${stacked ? " is-stacked" : ""}`} data-stack-target={stackTargeted ? "true" : undefined} data-hover-source={hoverSource ? "true" : undefined}>
      <button type="button" className={`zone-pile-card-row${chosen ? " is-chosen" : ""}${ordered && card.position == null && badge && !card.card_back ? " is-position-unknown" : ""}`}
        aria-label={rowLabel || ui("Face-down card")}
        title={previews && hoverLabel === card.name ? undefined : hoverLabel}
        data-object-id={unpreviewable(card) ? undefined : card.id} data-zone-card={zone}
        data-target-legal={legal ? "true" : undefined} data-stack-target={stackTargeted ? "true" : undefined}
        data-hover-source={hoverSource ? "true" : undefined} aria-disabled={disabled || undefined}
        onPointerEnter={(event) => {
          setRowHoveredId(card.id);
          if (event.pointerType === "touch" || !isFaceUpZoneCard(card) || unpreviewable(card)) return;
          hoverCard(card.id);
        }}
        onPointerLeave={(event) => {
          setRowHoveredId((current) => (String(current) === String(card.id) ? null : current));
          if (event.pointerType !== "touch") clearHover();
        }}
        onFocus={() => {
          if (isFaceUpZoneCard(card) && !unpreviewable(card)) hoverCard(card.id);
        }}
        onBlur={() => clearHover()}
        onClick={(event) => {
          if (disabled || (castIntent && state?.decision?.kind !== "targets")) return;
          if (choosingObject && legal) {
            // Searches take several picks: leave the zone open, add the card,
            // and let its check be the only way back out.
            requestObjectSelection(card.id, "add");
            return;
          }
          if (choosingTarget && legal) {
            clearAnchoredCardPreview();
            clearHover();
            window.dispatchEvent(new CustomEvent("ironsmith:target-choice", {
              detail: { target: { kind: "object", object: Number(card.id) } },
            }));
            changeOpen(false);
            return;
          }
          if (choosingOption && legal) {
            const option = (decision.options || []).find((candidate) =>
              candidate.object_id != null && String(candidate.object_id) === String(card.id)
            );
            if (option) {
              window.dispatchEvent(new CustomEvent("ironsmith:select-option-choice", {
                detail: { optionIndex: option.index },
              }));
              changeOpen(false);
              return;
            }
          }
          const anchor = event.currentTarget;
          if (unpreviewable(card)) {
            // A remembered library card stands for no object: nothing to
            // select or act on, but its name is known, so it can be read.
            clearAnchoredCardPreview();
            if (card.name && !card.card_back) {
              setNamedPreview({ name: card.name, anchorRect: (anchor.closest(".zone-pile-menu") ?? anchor).getBoundingClientRect() });
            }
            return;
          }
          onCardClick?.(event, card);
          // A zone card is an explicit selection, so show its full frame
          // immediately while keeping the normal inspector selection in sync.
          // Do this after onCardClick because that callback clears any previous
          // anchored preview as part of changing the selected object.
          if (isFaceUpZoneCard(card) && !unpreviewable(card)) {
            showAnchoredCardPreview(card.id, anchor, { placement: "zone" });
          }
          if (choosingTarget || choosingObject) changeOpen(false);
        }}>
        {card.card_back ? <img src={HIDDEN_CARD_BACK_IMAGE_URL} alt="" draggable={false} /> : <ZoneArt card={card} />}
        {badge != null ? <span className="zone-pile-position" aria-hidden="true">{badge}</span> : null}
        {stacked ? <span className="zone-pile-stack-count" aria-hidden="true">×{card.stack_count}</span> : null}
        {card.known_face_down ? <span className="zone-pile-known-face-down" aria-hidden="true"><LookEyeGlyph /></span> : null}
      </button>
      {chosen && <SelectionCheckBadge objectId={card.id} />}
    </span>;
  };

  // While this perspective knows hidden cards in here, a small eye sits above
  // the glyph and hovering the zone shows them.
  const triggerContent = variant === "icon"
    ? <>
      {zone === "library" ? <LibraryStack count={count} /> : <ZoneIcon zone={zone} />}
      <span className="zone-pile-count-stack">
        {looking && <span className="zone-pile-look" aria-hidden="true"><LookEyeGlyph /></span>}
        <span className="zone-pile-count">{count}</span>
      </span>
    </>
    : <ZoneArt card={open ? topCard : collapsedCard} />;
  return (<>
    <Popover open={open && cards.length > 0} onOpenChange={changeOpen}>
      {/* The slot carries its transitions inline, so the growth a legal target
          brings has to be listed here too or the stylesheet's is overridden. */}
      <div className={`zone-pile-slot zone-pile-slot--${variant}`} style={{
        transition: `opacity 120ms ease, transform ${ZONE_TARGET_GROW_MS}ms ease`,
      }}>
      {variant === "art" && <ZonePileLabel label={ui(label)} count={count} />}
      <PopoverTrigger asChild>
        <button ref={triggerRef} type="button" className={`zone-pile zone-pile--${variant}`} data-zone-pile={zone}
          data-looking={looking ? "true" : undefined}
          data-fresh-look={fresh ? "true" : undefined}
          title={beside ? `${ui(label)}: ${count}` : undefined}
          data-zone-owner={String(player.id ?? player.index)}
          data-option-hovered={optionHoveredCard ? "true" : undefined}
          data-zone-card={!open && optionHoveredCard ? zone : undefined}
          data-object-id={!open && optionHoveredCard ? optionHoveredCard.id : undefined}
          data-has-targets={hasLegalCards ? "true" : undefined}
          aria-label={ui("{0}'s {1}, {2} cards. Open zone", { 0: player.name, 1: ui(label), 2: count })}
          onPointerEnter={(event) => {
            if (zone === "look") dismissedRef.current = false;
            if (event.pointerType !== "touch") keepOpen();
          }}
          onPointerLeave={(event) => {
            if (!(event.relatedTarget instanceof Node) || !menuRef.current?.contains(event.relatedTarget)) dismissedRef.current = false;
            pointerInsideRef.current = event.relatedTarget instanceof Node && Boolean(menuRef.current?.contains(event.relatedTarget));
            closeAfterLeave();
          }}
          onPointerDown={(event) => event.stopPropagation()}
          onClick={(event) => {
            event.stopPropagation();
            if (event.detail > 0 && event.pointerType !== "touch") event.preventDefault();
            onTriggerClick?.(event);
          }}>
          {triggerContent}
        </button>
      </PopoverTrigger>
      {chosenInPile ? (
        <SelectionCheckBadge
          objectId={chosenInPile.id}
          className="zone-pile-check"
          label={ui("Deselect {0}", { 0: chosenInPile.name || "card" })}
        />
      ) : null}
      </div>
      {/* Keep the top card over its pile and extend the strip to the left. */}
      <PopoverContent ref={menuRef} className={`zone-pile-menu zone-pile-menu--${variant}`} side="left" align={beside ? "center" : "start"}
        sideOffset={beside ? 6 : -(stripBounds.cardWidth + 6)} alignOffset={beside ? 0 : -6} avoidCollisions={beside} collisionPadding={8}
        updatePositionStrategy={zone === "look" ? "always" : "optimized"}
        data-local-zone-strip={samePlayerId(player.id ?? player.index, state?.perspective) ? "true" : undefined}
        style={{ "--zone-strip-width": `${stripBounds.width}px`, "--zone-strip-card-width": `${stripBounds.cardWidth}px` }}
        aria-label={ui("{0}'s {1}", { 0: player.name, 1: ui(label) })}
        onInteractOutside={(event) => {
          if (isPreviewTarget(event.target)) event.preventDefault();
        }}
        onOpenAutoFocus={(event) => event.preventDefault()}
        onCloseAutoFocus={(event) => event.preventDefault()}
        onPointerEnter={() => {
          pointerInsideRef.current = true;
          clearTimeout(closeTimerRef.current);
        }}
        onPointerLeave={(event) => {
          if (open && event.relatedTarget instanceof Node && !triggerRef.current?.contains(event.relatedTarget)) dismissedRef.current = false;
          pointerInsideRef.current = event.relatedTarget instanceof Node && Boolean(triggerRef.current?.contains(event.relatedTarget) || isPreviewTarget(event.relatedTarget));
          closeAfterLeave();
        }}
        onClick={(event) => event.stopPropagation()}
        onPointerDown={(event) => event.stopPropagation()}>
        <div className="zone-pile-card-list" onWheel={(event) => {
          if (Math.abs(event.deltaY) > Math.abs(event.deltaX)) {
            event.currentTarget.scrollLeft += event.deltaY;
          }
        }}>
          {remainingCards.map(renderCard)}
        </div>
        {topCard ? renderCard(topCard) : <div className="zone-pile-card-row"><ZoneArt /></div>}
      </PopoverContent>
    </Popover>
    {open && namedPreview ? <NamedCardPreview name={namedPreview.name} anchorRect={namedPreview.anchorRect} onClose={closeNamedPreview} /> : null}
  </>);
}

// Face-down exiled cards this perspective knows come first, wearing their
// faces; the rest keep the engine's order.
function exileCardsWithKnownFaces(player, known) {
  const names = new Map(known.map((card) => [String(card.id), card]));
  const cards = zonePileCards(player, "exile");
  const knownCards = cards.filter((card) => names.has(String(card.id)))
    .map((card) => ({ ...card, ...names.get(String(card.id)), face_down: false, known_face_down: true }));
  return [...knownCards, ...cards.filter((card) => !names.has(String(card.id)))];
}

// One zone: its glyph and count, marked with an eye while this perspective
// knows cards inside it that are hidden from the table.
function ZoneIconRow({ player, zone, onCardClick, legalTargetObjectIds, onOpenDecklist }) {
  const { state } = useGame();
  const looked = zone === "library" || zone === "exile" ? lookedZoneCards(state, player, zone) : [];
  const fresh = looked.length > 0 && freshLookInZone(state, player, zone);
  // Our whole deck is always listed; the eye marks only position knowledge.
  const looking = zone === "library" ? fresh || knowsLibraryPositions(looked) : looked.length > 0;
  const count = zone === "library" ? Math.max(0, Number(player.library_size) || 0) : undefined;
  return <div className="zone-icon-row" data-zone-row={zone} data-zone-owner={String(player.id ?? player.index)}>
    <ZonePile player={player} zone={zone} variant="icon" count={count} looking={looking} fresh={fresh}
      cardsOverride={zone === "library" ? looked : zone === "exile" ? exileCardsWithKnownFaces(player, looked) : undefined}
      onTriggerClick={zone === "library" && onOpenDecklist ? () => onOpenDecklist(player) : null}
      onCardClick={onCardClick} legalTargetObjectIds={legalTargetObjectIds} />
  </div>;
}

export default function PlayerZonePiles({ player, onCardClick, legalTargetObjectIds, leadingRail = null, priorityControls = null, onOpenDecklist = null }) {
  const { state } = useGame();
  const ref = useRef(null);
  useLayoutEffect(() => {
    const piles = ref.current;
    const container = piles?.parentElement;
    if (!container) return undefined;
    const row = container.querySelector(".battlefield-row");
    let frame;
    const measure = () => {
      const writes = [];
      let moved = false;
      const write = (element, property, value) => {
        if (element.style.getPropertyValue(property) !== value) writes.push(() => element.style.setProperty(property, value));
      };
      const bounds = container.getBoundingClientRect();
      // A flying card drifts inside its scene object. The object's position
      // anchors the piles and mana clearance even while the face is moving.
      const cards = Array.from(container.querySelectorAll(row?.battlefieldScene
        ? ".battlefield-scene-object" : ".battlefield-row-card"))
        .map((card) => card.getBoundingClientRect()).filter((rect) => rect.width > 0 && rect.height > 0);
      const rowBounds = row?.getBoundingClientRect();
      const top = cards.length ? Math.min(...cards.map((card) => card.top)) : (rowBounds?.top ?? bounds.top) + 12;
      const cardWidth = cards[0]?.width || (row ? parseFloat(getComputedStyle(row).getPropertyValue("--bf-card-width")) : 72) || 72;
      const board = container.closest(".my-zone-board-shell");
      // Read geometry before writing styles; target highlights must not force
      // another synchronous layout of the entire battlefield.
      const boardBounds = board?.getBoundingClientRect();
      const pilesBounds = board ? piles.getBoundingClientRect() : null;
      const containerClientTop = container.clientTop;
      let pileWidth = Math.min(56, cardWidth * 0.7);
      if (piles.dataset.opponentZonePiles === "true"
        && window.innerWidth >= 721
        && piles.closest('.table-shell[data-focused-hud="true"]:not([data-multiplayer-board="true"])')) {
        // This rail starts at the top of the lane. Fit every pile and label
        // inside the opponent panel, whose overflow clips the last card.
        const panelBottom = container.closest(".battlefield-subpanel")?.getBoundingClientRect().bottom ?? bounds.bottom;
        const slots = piles.querySelectorAll(":scope > .zone-pile-slot, :scope > .zone-icon-row").length;
        const available = Math.max(0, Math.min(bounds.bottom, panelBottom) - bounds.top - 16);
        if (slots > 0) {
          // Reserve the label plus border/rounding space for each card.
          const cardHeight = Math.max(0, (available - slots * 22 - (slots - 1) * 6) / slots);
          pileWidth = Math.min(pileWidth, cardHeight * 63 / 88);
        }
      }
      write(piles, "--zone-pile-width", `${pileWidth}px`);
      if (board) {
        write(board, "--battlefield-objects-top", `${Math.max(0, top - boardBounds.top)}px`);
        const zoneTop = Math.max(0, top - boardBounds.top);
        const pilesTop = Math.max(0, boardBounds.top + zoneTop - bounds.top - containerClientTop);
        const nextPilesTop = bounds.top + containerClientTop + pilesTop;
        write(piles, "--zone-piles-top", `${pilesTop}px`);
        if (piles.dataset.localZonePiles === "true") {
          let lift = 0;
          const column = piles.querySelector(":scope > .zone-icon-row, :scope > .zone-pile-slot")?.getBoundingClientRect();
          if (column && piles.closest('.table-shell[data-focused-hud="true"]')) {
            const ceiling = [...document.querySelectorAll('[data-opponent-zone-piles="true"] :is(.zone-icon-row, .zone-pile-slot)')]
              .map((slot) => slot.getBoundingClientRect())
              .filter((rect) => rect.width > 0 && rect.left < column.right && rect.right > column.left
                && rect.bottom <= nextPilesTop)
              .reduce((bottom, rect) => Math.max(bottom, rect.bottom + LOCAL_PILES_CLEARANCE), -Infinity);
            const room = nextPilesTop - ceiling;
            lift = Math.max(0, Math.min(LOCAL_PILES_MAX_LIFT, room));
          }
          // Zones stay anchored to the board; decisions reserve a separate
          // horizontal lane and must never lift this column.
          const rows = [...piles.querySelectorAll(":scope > .zone-icon-row")]
            .map((row) => row.getBoundingClientRect()).filter((rect) => rect.height > 0);
          if (rows.length && board) {
            const currentShift = parseFloat(piles.style.getPropertyValue("--local-zone-rows-shift")) || 0;
            const left = Math.min(...rows.map((rect) => rect.left));
            const right = Math.max(...rows.map((rect) => rect.right));
            const pileDelta = nextPilesTop - pilesBounds.top;
            const restingTop = Math.min(...rows.map((rect) => rect.top)) - currentShift + pileDelta;
            const restingBottom = Math.max(...rows.map((rect) => rect.bottom)) - currentShift + pileDelta;
            // The priority controls hang below the piles, out of flow, so the
            // piles stop short of the board bottom by the controls' height.
            const controls = piles.querySelector(":scope > .zone-priority-controls");
            const floor = boardBounds.bottom - LOCAL_PILES_CLEARANCE - (controls ? controls.offsetHeight + 6 : 0);
            const ceiling = [...document.querySelectorAll('[data-opponent-zone-piles="true"] .zone-icon-row')]
              .map((row) => row.getBoundingClientRect())
              .filter((rect) => rect.width > 0 && rect.left < right && rect.right > left)
              .reduce((bottom, rect) => Math.max(bottom, rect.bottom + LOCAL_PILES_CLEARANCE), 0);
            let shift = floor - restingBottom;
            // Rising above a tall dock must not land on the phase track's
            // stops; the column then clears them too.
            const height = restingBottom - restingTop;
            for (const stop of document.querySelectorAll(".phase-track-stop-button")) {
              const rect = stop.getBoundingClientRect();
              const top = restingTop + shift;
              if (rect.width > 0 && rect.left < right && rect.right > left
                && rect.top < top + height && rect.bottom > top) {
                shift = Math.min(shift, rect.top - LOCAL_PILES_CLEARANCE / 2 - restingBottom);
              }
            }
            shift = Math.max(ceiling - restingTop, shift);
            const nextShift = `${Math.round(shift)}px`;
            if (piles.style.getPropertyValue("--local-zone-rows-shift") !== nextShift) {
              write(piles, "--local-zone-rows-shift", nextShift);
              moved = true;
            }
          }
          const nextLift = `${Math.round(lift)}px`;
          if (piles.style.getPropertyValue("--local-piles-lift") !== nextLift) {
            write(piles, "--local-piles-lift", nextLift);
            moved = true;
          }
        }
        // Chat hangs 6px under Exile; give it whatever the board has left.
        write(piles, "--exile-chat-room", `${Math.max(0, boardBounds.bottom - nextPilesTop - pilesBounds.height - 12)}px`);
        // The stack anchor is independent of the zone column.
        const stackTop = 12;
        write(board, "--stack-area-top", `${stackTop}px`);
        // Card positions only determine whether a mana rail precedes the stack.
        const fieldCards = row?.battlefieldScene ? cards : [...(row?.querySelectorAll('.game-card') || [])]
          .map(card => card.getBoundingClientRect()).filter(rect => rect.width > 0 && rect.height > 0);
        const firstColumnLeft = fieldCards.length ? Math.min(...fieldCards.map(rect => rect.left)) : Math.min(360, window.innerWidth * .24);
        // The stack starts past our mana column, which widens as pools fill.
        const manaRight = piles.dataset.localZonePiles === "true"
          ? [...document.querySelectorAll(LOCAL_MANA_RAILS)]
            .map((rail) => rail.getBoundingClientRect())
            .filter((rect) => rect.width > 0 && rect.width < 160 && rect.left < firstColumnLeft)
            .reduce((right, rect) => Math.max(right, rect.right), 0)
          : 0;
        const railLeft = manaRight > 0 ? manaRight + 6 : 0;
        write(board, '--stack-mana-clearance', `${railLeft}px`);
        // The battlefield reserves this lane. Deriving its width from the
        // first card creates a feedback loop as that card moves out of its way.
        const railWidth = `${Math.max(240, Math.min(360, window.innerWidth * .24))}px`;
        if (board.style.getPropertyValue('--stack-frame-rail-width') !== railWidth) write(board, '--stack-frame-rail-width', railWidth);
        write(board, '--stack-frame-rail-left', `${railLeft - boardBounds.left}px`);
      }
      // Every geometry read above sees the same layout. Apply changes together;
      // ResizeObserver supplies another measurement if pile dimensions change.
      for (const apply of writes) apply();
      if (moved) window.dispatchEvent(new Event(ZONE_PILES_MOVED_EVENT));
    };
    const schedule = () => { cancelAnimationFrame(frame); frame = requestAnimationFrame(measure); };
    schedule();
    // The action dock for a new decision mounts and grows after this commit.
    const settleTimers = piles.dataset.localZonePiles === "true" ? [120, 450].map((delay) => setTimeout(schedule, delay)) : [];
    const observer = new ResizeObserver(schedule);
    observer.observe(container);
    observer.observe(piles);
    if (row) observer.observe(row);
    if (piles.dataset.localZonePiles === "true") {
      document.querySelectorAll(".battlefield-human-action-dock").forEach((dock) => observer.observe(dock));
      document.querySelectorAll(LOCAL_MANA_RAILS).forEach((rail) => observer.observe(rail));
      piles.querySelectorAll(":scope > .zone-priority-controls").forEach((controls) => observer.observe(controls));
    }
    const mutations = new MutationObserver((records) => {
      // Card internals change for hover, targeting and animation. Only the
      // grid and its positioned wrappers determine the piles' placement.
      const layoutClasses = (value) => (value || "").split(/\s+/)
        .filter(name => name.startsWith("battlefield-row-card--") || name === "tapped").join(" ");
      if (records.some(({ target, type, attributeName, oldValue }) => {
        if (target === row) return true;
        if (row.battlefieldScene) {
          return target instanceof Element && target.matches(".battlefield-scene-object")
            && attributeName === "style" && oldValue !== target.getAttribute("style");
        }
        if (!(target instanceof Element) || !target.matches(".battlefield-row-card")) return false;
        if (type !== "attributes") return false;
        if (attributeName === "class") return layoutClasses(oldValue) !== layoutClasses(target.className);
        return oldValue !== target.getAttribute(attributeName);
      })) schedule();
    });
    if (row) mutations.observe(row, { attributes: true, attributeOldValue: true, childList: true, subtree: true, attributeFilter: ["style", "class"] });
    window.addEventListener("resize", schedule);
    return () => { cancelAnimationFrame(frame); settleTimers.forEach(clearTimeout); observer.disconnect(); mutations.disconnect(); window.removeEventListener("resize", schedule); };
  // A new decision can grow the action dock the local zones must clear.
  }, [player, state?.decision]);
  const isLocal = samePlayerId(player.id ?? player.index, state?.perspective);
  const zones = ["exile", ...pileZonesFor(state).map(zone => zone === "exile" ? "library" : zone)];
  // Our own commander lives in the pseudo-hand, so only opponents show a
  // command zone.
  if (!isLocal) zones.reverse();
  return <>
    <div ref={ref} className="player-zone-piles" data-player-zone-piles
      data-local-zone-piles={isLocal ? "true" : undefined}
      data-opponent-zone-piles={!isLocal ? "true" : undefined}>
      {/* Spans the piles' own height, so anything here lines up with them. */}
      {leadingRail}
      {priorityControls}
      {zones.filter((zone) => !(isLocal && zone === "command")).map((zone) => zone === "command"
        ? <ZonePile key={zone} player={player} zone={zone}
          onCardClick={onCardClick} legalTargetObjectIds={legalTargetObjectIds} />
        : <ZoneIconRow key={zone} player={player} zone={zone} onOpenDecklist={onOpenDecklist}
          onCardClick={onCardClick} legalTargetObjectIds={legalTargetObjectIds} />)}
    </div>
    {isLocal && <div className="player-zone-chat-dock"><PlayerClock player={player} className="player-clock--local" /><LobbyChat /></div>}
  </>;
}
