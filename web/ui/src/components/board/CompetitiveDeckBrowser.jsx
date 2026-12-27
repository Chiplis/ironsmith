import { catalogFormats } from "@/lib/catalog-formats";
import { readRecentlyPlayedDecks, pickFeaturedDecks, rememberDeckChoice } from "@/lib/recent-decks";
import { memo, useCallback, useDeferredValue, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import useUiText from "@/i18n/useUiText";
import { Button } from "@/components/ui/button";
import { deckCatalogEntryToMtgoText, importDeckCatalogEntry } from "@/lib/deck-catalog-import";
import { loadCatalogDeckDetail, loadCatalogIndex, filterCatalogEntries, searchCatalogEntries } from "@/lib/catalog-client";
import { parseDeckList } from "@/lib/decklists";
import { DeckArt, ManaPips } from "@/components/deck/DeckCatalogParts";
import { completeManaProfile, entryColors } from "@/lib/deck-catalog-view";
import useLegalDeckEntries from "@/hooks/useLegalDeckEntries";
import { ManaSymbol } from "@/lib/mana-symbols";

const fieldClass = "w-full bg-[var(--flat-well)] px-3 py-2 text-[13px] text-[var(--flat-ink)] outline-none transition-colors focus:bg-[#101114] focus-visible:ring-1 focus-visible:ring-[var(--flat-ink-bright)]/35";
const selectClass = `${fieldClass} pr-12`;
const selectStyle = {
  appearance: "none",
  backgroundImage: "url(\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 20 20' fill='none' stroke='%23b8aa8e' stroke-linecap='round' stroke-linejoin='round' stroke-width='1.8'%3E%3Cpath d='m5 7 5 5 5-5'/%3E%3C/svg%3E\")",
  backgroundPosition: "right 1.35rem center",
  backgroundRepeat: "no-repeat",
  backgroundSize: "0.9rem",
};
const FEATURED_COLLECTION = "last-major-events";
const manaOptions = ["W", "U", "B", "R", "G", "C"];
function ActionSpinner() {
  return <svg viewBox="0 0 20 20" className="h-3.5 w-3.5 animate-spin" aria-hidden="true"><circle cx="10" cy="10" r="7" fill="none" stroke="currentColor" strokeOpacity="0.25" strokeWidth="2" /><path d="M17 10a7 7 0 0 0-7-7" fill="none" stroke="currentColor" strokeLinecap="round" strokeWidth="2" /></svg>;
}

function isMajorEntry(entry) {
  const event = String(entry?.event || "").toLocaleLowerCase("en-US");
  const tags = (entry?.tags || []).join(" ").toLocaleLowerCase("en-US");
  return /(pro tour|grand prix|regional|championship|scg|open|showcase|spotlight|qualifier)/.test(`${event} ${tags}`);
}

function buildRecentIds(entries) {
  const datedEntries = entries
    .map((entry) => ({ id: entry?.id, timestamp: Date.parse(entry?.date || "") }))
    .filter(({ id, timestamp }) => id && Number.isFinite(timestamp));
  if (!datedEntries.length) return new Set(entries.map((entry) => entry?.id).filter(Boolean));
  const newestTimestamp = Math.max(...datedEntries.map(({ timestamp }) => timestamp));
  const recentCutoff = newestTimestamp - (1000 * 60 * 60 * 24 * 30);
  return new Set(datedEntries.filter(({ timestamp }) => timestamp >= recentCutoff).map(({ id }) => id));
}

function isRecentEntry(entry, recentIds) {
  return entry?.collections?.includes("last-20-events") || recentIds.has(entry?.id);
}

function isMajorCollectionEntry(entry) {
  return entry?.collections?.includes(FEATURED_COLLECTION) || isMajorEntry(entry);
}

function sortDeckEntries(entries, sortMode, usageCounts) {
  return [...entries].sort((left, right) => {
    if (sortMode === "usage") {
      return (usageCounts.get(right) || 0) - (usageCounts.get(left) || 0)
        || String(right.date || "").localeCompare(String(left.date || ""))
        || String(left.id || "").localeCompare(String(right.id || ""));
    }
    if (sortMode === "placement") {
      return (Number(left.placement) || 9999) - (Number(right.placement) || 9999)
        || String(right.date || "").localeCompare(String(left.date || ""));
    }
    return String(right.date || "").localeCompare(String(left.date || ""))
      || (Number(left.placement) || 9999) - (Number(right.placement) || 9999)
      || String(left.id || "").localeCompare(String(right.id || ""));
  });
}

function matchesManaFilters(entry, activeMana, manaMatchMode) {
  if (!activeMana.length && manaMatchMode !== "exact") return true;
  const colors = entryColors(entry);
  if (manaMatchMode === "exact") {
    const coloredColors = colors.filter((color) => color !== "C");
    const requestedColored = activeMana.filter((color) => color !== "C");
    if (coloredColors.length !== requestedColored.length || !requestedColored.every((color) => coloredColors.includes(color))) return false;
  }
  return activeMana.every((color) => colors.includes(color));
}

function SideboardNotice({ removals = [] }) {
  const ui = useUiText();
  if (!removals.length) return null;
  const count = removals.reduce((total, removal) => total + removal.count, 0);
  return (
    <details className="mt-1 min-w-0 text-[10px] leading-4 text-[var(--flat-ink-bright)]" data-sideboard-notice="">
      <summary className="cursor-pointer rounded-sm focus-visible:outline focus-visible:outline-1 focus-visible:outline-[var(--flat-ink-bright)]">
        {ui("Sideboard adjusted · {0} removed", { 0: count })}
      </summary>
      <ul className="mt-1 grid gap-1 break-words text-[var(--flat-ink-soft)]">
        {removals.map((removal, index) => (
          <li key={index}>
            <span className="font-semibold text-[var(--flat-ink)]">{removal.count} × {removal.name}</span>
            {" — "}{removal.reasons.map(reason => ui(reason)).join(" ")}
          </li>
        ))}
      </ul>
    </details>
  );
}

// Played decks stay above the scrolling catalog; new players get three suggestions.
const FeaturedDeck = memo(function FeaturedDeck({ entry, isBusy, isCopying, isCopied, targetName, onSelect, onCopy }) {
  const ui = useUiText();
  const actionKey = `featured-${entry.id}`;
  return (
    <article className="flex min-w-0 items-center gap-2 overflow-hidden rounded-sm bg-[var(--flat-inset)] p-1.5" data-featured-deck={entry.id}>
      <DeckArt entry={entry} className="h-16 w-12 shrink-0" />
      <div className="grid min-w-0 flex-1 gap-1">
        <div className="truncate text-[13px] font-bold text-[var(--flat-ink)]" title={[entry.name || entry.archetype, entry.event].filter(Boolean).join(" · ")}>{entry.name || entry.archetype || ui("Unnamed deck")}</div>
        <ManaPips colors={entryColors(entry)} />
        <SideboardNotice removals={entry.removedSideboard} />
        <div className="flex gap-1">
          <Button type="button" variant="ghost" size="sm" className="h-7 flex-1 px-1 text-[10px] font-bold flat-button-gold" disabled={isBusy || isCopying} onClick={() => onSelect(entry, actionKey)} title={targetName ? ui("Use in {0}", { 0: targetName }) : ui("Use deck")}>
            {isBusy ? <ActionSpinner /> : ui("Use")}
          </Button>
          <Button type="button" variant="ghost" size="sm" className="h-7 flex-1 px-1 text-[10px] font-semibold flat-button" disabled={isBusy || isCopying} onClick={() => onCopy(entry, actionKey)} title={ui("Copy the list in MTGO format")}>
            {isCopying ? <ActionSpinner /> : isCopied ? ui("Copied") : ui("Copy MTGO")}
          </Button>
        </div>
      </div>
    </article>
  );
});

const CatalogDeckRow = memo(function CatalogDeckRow({ entry, actionKey, isBusy, targetName, onSelect }) {
  const ui = useUiText();
  const manaProfile = completeManaProfile(entry);
  const predominantLands = (manaProfile?.predominantLands || []).slice(0, 2);
  const source = [entry.event || ui("Unknown event"), String(entry.format || "").toUpperCase()].filter(Boolean).join(" · ");
  // The row shows where and when; placement, counts and lands stay one hover
  // away rather than crowding the line.
  const details = [
    source,
    ...(entry.placement ? [ui("place #{0}", { 0: entry.placement })] : []),
    entry.sideboardCount
      ? ui("{0} cards + {1} SB", { 0: entry.mainboardCount || "?", 1: entry.sideboardCount })
      : ui("{0} cards", { 0: entry.mainboardCount || "?" }),
    ...(manaProfile ? [ui("{0} lands", { 0: manaProfile.landCount })] : []),
    ...(predominantLands.length ? [predominantLands.map(({ name, count }) => `${name} ${count}`).join(", ")] : []),
  ].filter(Boolean).join(" · ");

  return (
    <article className="flex min-w-0 items-center gap-2.5 rounded-sm p-1.5 transition-colors hover:bg-[var(--flat-inset)]" data-deck-row={entry.id} title={details}>
      <DeckArt entry={entry} className="h-[40px] w-[56px] rounded-sm" />
      <div className="min-w-0 flex-1">
        <div className="flex min-w-0 items-baseline gap-2">
          <span className="min-w-0 flex-1 truncate text-[12px] font-bold text-[var(--flat-ink)]">{entry.name || entry.archetype || ui("Unnamed deck")}</span>
          <span className="shrink-0 text-[10px] text-[var(--flat-ink-mute)]">{entry.date || ui("no date")}</span>
        </div>
        <div className="flex min-w-0 items-center gap-2">
          <ManaPips colors={entryColors(entry)} size={11} />
          <span className="min-w-0 truncate text-[10px] text-[var(--flat-ink-mute)]">{source}</span>
        </div>
        <SideboardNotice removals={entry.removedSideboard} />
      </div>
      <Button type="button" variant="ghost" size="sm" className="h-7 w-[64px] max-w-[64px] shrink-0 truncate px-1 text-[10px] font-bold flat-button-gold" disabled={isBusy} onClick={() => onSelect(entry, actionKey)} title={targetName ? ui("Use in {0}", { 0: targetName }) : ui("Use deck")}>
        {isBusy ? <ActionSpinner /> : ui("Use")}
      </Button>
    </article>
  );
});

const SavedDeckRow = memo(function SavedDeckRow({ preset, isBusy, onSelect, targetName }) {
  const ui = useUiText();
  return (
    <article className="flex min-w-0 items-center gap-2.5 rounded-sm p-1.5 transition-colors hover:bg-[var(--flat-inset)]" data-saved-deck={preset.key}>
      <div className="flex h-[40px] w-[56px] shrink-0 items-center justify-center rounded-sm bg-[var(--flat-inset)] text-[10px] font-bold text-[var(--flat-ink-mute)]" aria-hidden="true">
        {ui("Saved")}
      </div>
      <div className="min-w-0 flex-1">
        <div className="flex min-w-0 items-baseline gap-2">
          <span className="min-w-0 flex-1 truncate text-[12px] font-bold text-[var(--flat-ink)]">{preset.name}</span>
          <span className="shrink-0 text-[10px] text-[var(--flat-ink-mute)]">{ui("{0} cards", { 0: preset.cardCount })}</span>
        </div>
        <div className="truncate text-[10px] text-[var(--flat-ink-mute)]">{preset.playerName}</div>
        <SideboardNotice removals={preset.removedSideboard} />
      </div>
      <Button type="button" variant="ghost" size="sm" className="h-7 w-[64px] max-w-[64px] shrink-0 truncate px-1 text-[10px] font-bold flat-button-gold" disabled={isBusy} onClick={() => onSelect(preset)} title={targetName ? ui("Use in {0}", { 0: targetName }) : ui("Use deck")}>
        {ui("Use")}
      </Button>
    </article>
  );
});

// The catalog holds hundreds of decks. Mounting every row (art, mana pips,
// tooltips) at once froze each lobby tab switch for seconds, so the list
// renders a page and grows as its end scrolls near.
const LIST_PAGE = 36;

// `lockFormat` pins the catalog to `initialFormat`: a lobby only offers decks
// for the format its host picked.
export default function CompetitiveDeckBrowser({ onSelect, targetName = "", savedDecks = [], initialFormat = "modern", onFormatChange, lockFormat = false, legalityFormat = null, allowUnreleased = false }) {
  const ui = useUiText();
  const [catalog, setCatalog] = useState(null);
  const [recentDecks] = useState(readRecentlyPlayedDecks);
  const [catalogFormat, setCatalogFormat] = useState(initialFormat);
  const [query, setQuery] = useState("");
  const [loading, setLoading] = useState(true);
  const [busyId, setBusyId] = useState("");
  const [copyingId, setCopyingId] = useState("");
  const [copiedId, setCopiedId] = useState("");
  const [error, setError] = useState("");
  const [activeMana, setActiveMana] = useState([]);
  const [manaMatchMode, setManaMatchMode] = useState("include");
  const [sortMode, setSortMode] = useState("recent");
  const [view, setView] = useState("all");
  const busyRef = useRef("");
  const copyingRef = useRef("");
  const listRef = useRef(null);
  const listScrollTopRef = useRef(0);
  const explicitScrollResetRef = useRef(false);
  const sentinelRef = useRef(null);
  const [rowLimit, setRowLimit] = useState(LIST_PAGE);
  const deferredQuery = useDeferredValue(query);
  // Narrowing the results while scrolled halfway down a long list leaves the
  // reader looking at whatever happens to be under the viewport, so every
  // filter change returns to the top of the list.
  const resetScroll = useCallback(() => {
    explicitScrollResetRef.current = true;
    listScrollTopRef.current = 0;
    listRef.current?.scrollTo?.({ top: 0 });
    setRowLimit(LIST_PAGE);
  }, []);

  useEffect(() => {
    let active = true;
    setCatalog(null);
    setLoading(true);
    setError("");
    loadCatalogIndex({ format: catalogFormat })
      .then((nextCatalog) => {
        if (active) setCatalog(nextCatalog);
      })
      .catch((loadError) => {
        if (active) setError(loadError.message || ui("Could not load the catalog"));
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [catalogFormat, ui]);

  // The workspace owns the session's saved decks, so saving or deleting one
  // there refreshes this tab without the browser re-reading storage.
  const allSavedPresets = useMemo(
    () => savedDecks.flatMap((preset) => (preset.texts || [])
      .map((text, playerIndex) => ({
        key: `${preset.name}:${playerIndex}`,
        name: preset.name,
        playerName: preset.playerNames?.[playerIndex] || ui("Player {0}", { 0: playerIndex + 1 }),
        cardCount: parseDeckList(text).length,
        text,
      }))
      .filter((preset) => preset.cardCount > 0)),
    [savedDecks, ui],
  );

  // Rank against the complete index. Recomputing popularity or date windows
  // from the growing validated subset would move already-visible rows.
  const recentIds = useMemo(() => buildRecentIds(catalog?.decks || []), [catalog]);
  const usageCounts = useMemo(() => {
    if (sortMode !== "usage") return null;
    const counts = new Map();
    const keys = new Map();
    for (const entry of catalog?.decks || []) {
      const key = String(entry?.archetype || entry?.name || "").trim().toLocaleLowerCase("en-US");
      keys.set(entry, key);
      if (key) counts.set(key, (counts.get(key) || 0) + 1);
    }
    return new Map([...keys].map(([entry, key]) => [entry, counts.get(key) || 0]));
  }, [catalog, sortMode]);
  const sortedCatalog = useMemo(
    () => sortDeckEntries(catalog?.decks || [], sortMode, usageCounts),
    [catalog, sortMode, usageCounts],
  );
  const searchResults = useMemo(() => {
    // Placement has no ID tie-breaker. Keep search relevance for decks
    // finishing in the same place on the same day.
    if (sortMode === "placement" && deferredQuery) {
      const matches = searchCatalogEntries(catalog?.decks, deferredQuery, {
        limit: sortedCatalog.length, searchIndex: catalog?.searchIndex,
      });
      return sortDeckEntries(matches, sortMode, usageCounts);
    }
    return filterCatalogEntries(sortedCatalog, deferredQuery, catalog?.searchIndex);
  }, [sortedCatalog, catalog, deferredQuery, sortMode, usageCounts]);
  const orderedCandidates = useMemo(() => {
    return searchResults.filter(entry => matchesManaFilters(entry, activeMana, manaMatchMode))
      .filter(entry => {
        if (view === FEATURED_COLLECTION) return isMajorCollectionEntry(entry);
        if (view === "last-20-events") return isRecentEntry(entry, recentIds);
        if (view === "mono-color") return entry?.collections?.includes("mono-color");
        return true;
      });
  }, [searchResults, activeMana, manaMatchMode, view, recentIds]);
  const orderedCatalog = useMemo(() => {
    const visible = new Set(orderedCandidates);
    return [...orderedCandidates, ...sortedCatalog.filter(entry => !visible.has(entry))];
  }, [orderedCandidates, sortedCatalog]);
  // Local lists need no detail requests. Settle them before catalog suggestions
  // so recent decks never arrive late and displace an existing suggestion.
  const legalityEntries = useMemo(() => [...allSavedPresets, ...recentDecks, ...orderedCatalog], [allSavedPresets, recentDecks, orderedCatalog]);
  // The extra legal row keeps the scroll sentinel mounted. Saved and recent
  // decks precede the catalog, so reserve room for all of them as well.
  const validationLimit = allSavedPresets.length + recentDecks.length + rowLimit + 1;
  const { legal, checking, error: legalityError } = useLegalDeckEntries(
    legalityEntries, legalityFormat, allowUnreleased, validationLimit,
  );
  const legalCatalog = useMemo(() => orderedCatalog.flatMap(entry => legal ? (legal.get(entry) ? [legal.get(entry)] : []) : [entry]), [orderedCatalog, legal]);
  const legalRecent = useMemo(() => recentDecks.flatMap(entry => legal ? (legal.get(entry) ? [legal.get(entry)] : []) : [entry]), [recentDecks, legal]);
  const savedPresets = useMemo(() => allSavedPresets.flatMap(entry => legal ? (legal.get(entry) ? [legal.get(entry)] : []) : [entry]), [allSavedPresets, legal]);
  const listedResults = useMemo(() => orderedCandidates.flatMap(entry => legal ? (legal.get(entry) ? [legal.get(entry)] : []) : [entry]), [orderedCandidates, legal]);
  const featuredResults = useMemo(() => {
    if (!legalityFormat) return pickFeaturedDecks(legalRecent, legalCatalog);
    return [...legalRecent, ...legalCatalog.filter(entry => !legalRecent.some(recent => recent.catalogId === entry.id || recent.id === entry.id))].slice(0, 3);
  }, [legalRecent, legalCatalog, legalityFormat]);
  const availableMana = useMemo(
    () => manaOptions.filter((color) => searchResults.some((entry) => entryColors(entry).includes(color))),
    [searchResults],
  );

  const views = useMemo(() => [
    { id: "all", label: ui("All decks") },
    { id: FEATURED_COLLECTION, label: ui("Last major events") },
    { id: "last-20-events", label: ui("Last 20 events") },
    { id: "mono-color", label: ui("Mono-color") },
    { id: "saved", label: ui("My decks") },
  ], [ui]);

  const clearFilters = useCallback(() => {
    setActiveMana([]);
    setManaMatchMode("include");
    resetScroll();
  }, [resetScroll]);

  const toggleMana = useCallback((color) => {
    setActiveMana((current) => {
      if (!current.includes(color)) return [...current, color];
      const next = current.filter((active) => active !== color);
      if (!next.length) setManaMatchMode("include");
      return next;
    });
    resetScroll();
  }, [resetScroll]);

  const handleSelect = useCallback(async (entry, actionKey) => {
    if (busyRef.current) return;
    busyRef.current = actionKey;
    setBusyId(actionKey);
    setError("");
    try {
      const deck = entry.deckText ? { deckText: entry.deckText, commanderText: entry.commanderText, deckName: entry.name }
        : importDeckCatalogEntry(await loadCatalogDeckDetail(entry, { format: catalogFormat }));
      rememberDeckChoice(deck, { ...entry, catalogId: entry.catalogId || entry.id });
      onSelect(deck);
    } catch (selectError) {
      setError(selectError.message || ui("Could not import this deck"));
    } finally {
      busyRef.current = "";
      setBusyId("");
    }
  }, [catalogFormat, onSelect, ui]);

  const handleSelectSaved = useCallback((preset) => {
    onSelect({ deckText: preset.deckText ?? preset.text, commanderText: preset.commanderText, deckName: preset.name });
  }, [onSelect]);

  const handleCopy = useCallback(async (entry, actionKey) => {
    if (copyingRef.current || busyRef.current) return;
    copyingRef.current = actionKey;
    setCopyingId(actionKey);
    setError("");
    try {
      const text = entry.deckText
        ? [entry.commanderText ? `Commander\n${entry.commanderText}\n\nDeck` : "", entry.deckText].filter(Boolean).join("\n")
        : deckCatalogEntryToMtgoText(await loadCatalogDeckDetail(entry, { format: catalogFormat }));
      if (navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(text);
      } else {
        const textarea = document.createElement("textarea");
        textarea.value = text;
        textarea.style.position = "fixed";
        textarea.style.opacity = "0";
        document.body.appendChild(textarea);
        textarea.select();
        document.execCommand("copy");
        textarea.remove();
      }
      setCopiedId(actionKey);
      window.setTimeout(() => setCopiedId((current) => current === actionKey ? "" : current), 900);
    } catch (copyError) {
      setError(copyError.message || ui("Could not copy the deck."));
    } finally {
      copyingRef.current = "";
      setCopyingId("");
    }
  }, [catalogFormat, ui]);

  const showingSaved = view === "saved";
  const visibleCount = showingSaved ? savedPresets.length : listedResults.length;
  const hasMoreRows = visibleCount > rowLimit;

  // Mount the next page once the list's end comes within a screen of view.
  useEffect(() => {
    const sentinel = sentinelRef.current;
    const list = listRef.current;
    if (!hasMoreRows || !sentinel || !list || typeof IntersectionObserver === "undefined") return undefined;
    const observer = new IntersectionObserver((records) => {
      if (records.some((record) => record.isIntersecting)) setRowLimit((limit) => limit + LIST_PAGE);
    }, { root: list, rootMargin: "0px 0px 100% 0px" });
    observer.observe(sentinel);
    return () => observer.disconnect();
  }, [hasMoreRows, rowLimit]);

  // Parent updates (for example, assigning a deck to a player) must not move
  // the catalog list. Filter and sort handlers mark their reset explicitly.
  useLayoutEffect(() => {
    // Only a list that was scrolled needs restoring; a scrollTo here forces
    // a layout of the whole sheet in the same frame.
    if (!explicitScrollResetRef.current && listScrollTopRef.current > 0) {
      listRef.current?.scrollTo?.({ top: listScrollTopRef.current });
    }
    explicitScrollResetRef.current = false;
  }, [catalog, listedResults, savedPresets, showingSaved]);

  return (
    <section className="flex min-h-0 flex-1 flex-col gap-1.5 bg-transparent" aria-label={ui("Browse decks")} data-deck-catalog="">
      <div className="flex items-center gap-3">
        <h2 className="shrink-0 text-[13px] font-bold text-[var(--flat-ink)]">{ui("Browse decks")}</h2>
        <label className="relative min-w-0 flex-1">
          <span className="sr-only">{ui("Search the catalog")}</span>
          <svg viewBox="0 0 20 20" className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-[var(--flat-ink-mute)]" aria-hidden="true"><circle cx="9" cy="9" r="5.5" fill="none" stroke="currentColor" strokeWidth="1.6" /><path d="m13.5 13.5 3 3" fill="none" stroke="currentColor" strokeLinecap="round" strokeWidth="1.6" /></svg>
          <input className={`${fieldClass} pl-8`} value={query} onChange={(event) => { setQuery(event.target.value); resetScroll(); }} placeholder={ui("Search by name, archetype, card, event…")} aria-label={ui("Search the catalog")} />
        </label>
      </div>
      <div className="deck-filters flex flex-wrap items-end gap-3">
        {!lockFormat && <label className="grid gap-1 text-[10px] font-bold text-[var(--flat-ink-mute)]">{ui("Format")}
          <select className={selectClass.replace("w-full", "w-auto min-w-[136px]")} style={selectStyle} value={catalogFormat} onChange={(event) => { setCatalogFormat(event.target.value); onFormatChange?.(event.target.value); resetScroll(); }}>
            {catalogFormats.map((formatOption) => <option key={formatOption.id} value={formatOption.id}>{formatOption.label}</option>)}
          </select>
        </label>}
        {availableMana.length ? <div className="grid min-w-0 gap-1 text-[10px] font-bold text-[var(--flat-ink-mute)]">{ui("Colors")}
          <div className="flex flex-wrap items-center gap-1" aria-label={ui("Catalog filters")}>
            {availableMana.map((color) => {
              const isActive = activeMana.includes(color);
              return <Button key={color} type="button" variant="ghost" size="sm" className={`h-8 w-8 max-w-8 rounded-full px-1 transition-colors ${isActive ? "bg-[var(--flat-gold-hover)]" : "hover:bg-[var(--flat-control)]"}`} aria-label={ui("Filter by {0} mana", { 0: color })} aria-pressed={isActive} onClick={() => toggleMana(color)}><ManaSymbol sym={color} size={17} interactive={false} /></Button>;
            })}
            {activeMana.length ? <Button type="button" variant="ghost" size="sm" className="h-7 px-1.5 text-[10px] font-semibold text-[var(--flat-ink-mute)] transition-colors hover:text-[var(--flat-ink)]" onClick={clearFilters}>{ui("Clear")}</Button> : null}
          </div>
        </div> : null}
        <label className="grid shrink-0 gap-1 text-[10px] font-bold text-[var(--flat-ink-mute)]">{ui("Sort")}
          <select className={selectClass.replace("w-full", "w-auto min-w-[140px]")} style={selectStyle} value={sortMode} onChange={(event) => { setSortMode(event.target.value); resetScroll(); }}>
            <option value="recent">{ui("Most recent")}</option>
            <option value="placement">{ui("Best placement")}</option>
            <option value="usage">{ui("Most played")}</option>
          </select>
        </label>
      </div>
      {activeMana.length ? <div className="flex items-center gap-0.5 self-start rounded-full bg-[var(--flat-panel)] p-0.5" aria-label={ui("Mana match mode")}>
        <Button type="button" variant="ghost" size="sm" className={`h-6 rounded-full px-2 text-[9px] font-bold ${manaMatchMode === "include" ? "bg-[var(--flat-gold-hover)] text-[var(--flat-ink)]" : "text-[var(--flat-ink-mute)] hover:text-[var(--flat-ink)]"}`} aria-pressed={manaMatchMode === "include"} title={ui("Includes these colors, even if the deck uses others")} onClick={() => { setManaMatchMode("include"); resetScroll(); }}>{ui("Includes")}</Button>
        <Button type="button" variant="ghost" size="sm" className={`h-6 rounded-full px-2 text-[9px] font-bold ${manaMatchMode === "exact" ? "bg-[var(--flat-gold-hover)] text-[var(--flat-ink)]" : "text-[var(--flat-ink-mute)] hover:text-[var(--flat-ink)]"}`} aria-pressed={manaMatchMode === "exact"} title={ui("Only these colors; C mana may be auxiliary")} onClick={() => { setManaMatchMode("exact"); resetScroll(); }}>{ui("Only these")}</Button>
      </div> : null}

      {featuredResults.length ? (
        <section className="grid gap-1" aria-label={ui("Featured decks")} data-featured-decks="">
          <div className="flex items-baseline gap-2">
            <h3 className="shrink-0 text-[11px] font-bold text-[var(--flat-ink-bright)]">{ui(recentDecks.length ? "Recently played" : "Try a deck")}</h3>
            <p className="truncate text-[10px] text-[var(--flat-ink-mute)]">{ui(recentDecks.length ? "Pick up where you left off" : "Three decks to get you started")}</p>
          </div>
          <div className="deck-suggestions grid grid-cols-3 gap-2">
            {featuredResults.map((entry) => (
              <FeaturedDeck
                key={entry.id}
                entry={entry}
                isBusy={busyId === `featured-${entry.id}`}
                isCopying={copyingId === `featured-${entry.id}`}
                isCopied={copiedId === `featured-${entry.id}`}
                targetName={targetName}
                onSelect={handleSelect}
                onCopy={handleCopy}
              />
            ))}
          </div>
        </section>
      ) : null}

      <div className="flex flex-wrap items-center gap-1">
        {views.map((tab) => (
          <button
            key={tab.id}
            type="button"
            className={`rounded-sm px-2 py-1 text-[11px] font-semibold transition-colors ${view === tab.id ? "bg-[var(--flat-gold)] text-[var(--flat-ink)]" : "text-[var(--flat-ink-mute)] hover:bg-[var(--flat-control)] hover:text-[var(--flat-ink)]"}`}
            aria-pressed={view === tab.id}
            data-catalog-tab={tab.id}
            onClick={() => { setView(tab.id); resetScroll(); }}
          >{tab.label}</button>
        ))}
        <span className="ml-auto text-[10px] uppercase tracking-wide text-[var(--flat-ink-mute)]">{ui("{0} decks", { 0: visibleCount })}</span>
      </div>

      <p className="min-h-4 text-[12px] text-[var(--flat-ink-soft)]" role="status">{loading ? ui("Loading index…") : checking ? ui("Checking decks…") : ""}</p>
      {(error || legalityError) ? <p className="text-[12px] text-red-300">{error || legalityError}</p> : null}
      {!loading && !checking && !error && !legalityError && !visibleCount ? (
        <p className="text-[12px] text-[var(--flat-ink-soft)]">{showingSaved && !allSavedPresets.length ? ui("You have no saved decks yet.") : ui("No results for this search.")}</p>
      ) : null}
      <div ref={listRef} onScroll={(event) => { listScrollTopRef.current = event.currentTarget.scrollTop; }} className="grid min-h-0 flex-1 auto-rows-min gap-x-3 overflow-y-auto overflow-x-hidden pr-1 xl:grid-cols-2" data-deck-catalog-list="">
        {showingSaved
          ? savedPresets.slice(0, rowLimit).map((preset) => (
            <SavedDeckRow key={preset.key} preset={preset} isBusy={Boolean(busyId)} targetName={targetName} onSelect={handleSelectSaved} />
          ))
          : listedResults.slice(0, rowLimit).map((entry) => (
            <CatalogDeckRow
              key={entry.id}
              entry={entry}
              actionKey={entry.id}
              isBusy={busyId === entry.id}
              targetName={targetName}
              onSelect={handleSelect}
            />
          ))}
        {hasMoreRows ? <div ref={sentinelRef} className="col-span-full h-px" aria-hidden="true" /> : null}
      </div>
    </section>
  );
}
