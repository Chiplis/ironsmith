import useSavedDecks from "@/hooks/useSavedDecks";
import useUiText from "@/i18n/useUiText";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useGame } from "@/context/GameContext";
import { DEFAULT_DUEL_AI, SEAT_AI_OPTIONS } from "@/lib/play-preferences.js";
import { preloadGameArt } from "@/lib/known-card-art";
import { Button } from "@/components/ui/button";
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from "@/components/ui/sheet";
import {
  findSavedDeckPreset,
  MATCH_FORMAT_COMMANDER,
  MATCH_FORMAT_NORMAL,
  parseCommanderList,
  parseDeckList,
  parseSideboardList,
  parseStickerList,
  removeSavedDeckPreset,
  saveSavedDeckPreset,
} from "@/lib/decklists";
import { PUBLIC_FORMATS, usesCommanders } from "@/lib/relay/formats";
import { deckFormatProblems, loadFormatCatalog } from "@/lib/relay/format-legality";
import CompetitiveDeckBrowser from "./CompetitiveDeckBrowser";
import PreservingTextarea from "@/components/ui/PreservingTextarea";

const fieldClass =
  "w-full bg-[var(--flat-well)] px-3 py-2 text-[13px] text-[var(--flat-ink)] outline-none transition-colors placeholder:text-[var(--flat-ink-mute)] focus:bg-[#101114] focus-visible:ring-1 focus-visible:ring-[var(--flat-ink-bright)]/35";
const selectClass = `${fieldClass} pr-12`;
const selectStyle = {
  appearance: "none",
  backgroundImage: "url(\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 20 20' fill='none' stroke='%23b8aa8e' stroke-linecap='round' stroke-linejoin='round' stroke-width='1.8'%3E%3Cpath d='m5 7 5 5 5-5'/%3E%3C/svg%3E\")",
  backgroundPosition: "right 1.35rem center",
  backgroundRepeat: "no-repeat",
  backgroundSize: "0.9rem",
};

// A decklist line, not interface copy: it stays in MTGO's own wording.
const MTGO_EXAMPLE_LINE = "4 Counterspell";

function ActionSpinner() {
  return <svg viewBox="0 0 20 20" className="h-3.5 w-3.5 animate-spin" aria-hidden="true"><circle cx="10" cy="10" r="7" fill="none" stroke="currentColor" strokeOpacity="0.25" strokeWidth="2" /><path d="M17 10a7 7 0 0 0-7-7" fill="none" stroke="currentColor" strokeLinecap="round" strokeWidth="2" /></svg>;
}

// Goldfish always offers four seats, whatever the current table holds: the
// game is rebuilt with the chosen player count when it starts.
const GOLDFISH_SEAT_COUNT = 4;
// [engine difficulty, engine name, localized style]
const DUEL_AI_OPTIONS = [
  ...SEAT_AI_OPTIONS.map(({ value, label }) => [value, label, value === "forge" ? "Rules-based" : null]),
  ["forge-cautious", "Forge", "Cautious"],
  ["forge-reckless", "Forge", "Reckless"],
  ["forge-experimental", "Forge", "Experimental"],
  ["forge-simulation", "Forge", "Simulation"],
];
const PLAYER_COUNT_MODES = {
  [MATCH_FORMAT_NORMAL]: [1, 2],
  [MATCH_FORMAT_COMMANDER]: [1, 2, 4],
};
const COMMANDER_SECTION = /(?:^|\n)Commanders?\s*\n([\s\S]*?)(?=\n(?:Deck|Sideboard|Stickers)\s*(?:\n|$)|$)/i;

function parseCommanderSection(text) {
  const section = String(text || "").match(COMMANDER_SECTION);
  return section ? parseCommanderList(section[1]) : [];
}

function stripDeckHeader(text) {
  return String(text || "").replace(/^\s*Deck\s*\r?\n/i, "");
}

function samePresetTexts(left, right) {
  const leftTexts = Array.isArray(left) ? left : [];
  const rightTexts = Array.isArray(right) ? right : [];
  if (leftTexts.length !== rightTexts.length) return false;
  return leftTexts.every((text, index) => String(text || "") === String(rightTexts[index] || ""));
}

function fitTextsToPlayers(players, texts) {
  return players.map((_, index) => stripDeckHeader(texts?.[index]));
}

function editorCountForTexts(modes, texts) {
  const highestFilledIndex = texts.reduce(
    (highest, text, index) => String(text || "").trim() ? index : highest,
    -1,
  );
  return modes.find((count) => count > highestFilledIndex) || modes[modes.length - 1];
}

export default function DeckLoadingView({ onTestDecks, onCancel, embedded = false, vsAi = false }) {
  const ui = useUiText();
  const {
    state,
    setStatus,
  } = useGame();
  const [aiDifficulty, setAiDifficulty] = useState(DEFAULT_DUEL_AI);
  const [firstPlayer, setFirstPlayer] = useState("random");
  const players = useMemo(
    () => Array.from({ length: vsAi ? 2 : GOLDFISH_SEAT_COUNT }, (_, index) => {
      const player = state?.players?.[index];
      return {
        id: player?.id ?? `seat-${index}`,
        name: vsAi ? (index === 0 ? ui("You") : ui("AI")) : player?.name || (index === 0 ? "Player 1" : `Bot ${index + 1}`),
      };
    }),
    [state?.players, ui, vsAi],
  );
  const [format, setFormat] = useState(vsAi ? "modern" : MATCH_FORMAT_NORMAL);
  const [texts, setTexts] = useState(() => players.map(() => ""));
  useEffect(() => {
    const timer = setTimeout(() => preloadGameArt({
      decks: texts.map(parseDeckList),
      commanders: texts.map(parseCommanderSection),
      sideboards: texts.map(parseSideboardList),
    }, { knownOnly: true }), 400);
    return () => clearTimeout(timer);
  }, [texts]);
  const [deckLabels, setDeckLabels] = useState(() => players.map(() => ""));
  const { decks: savedPresets, setDecks: setSavedPresets } = useSavedDecks();
  const [selectedPresetName, setSelectedPresetName] = useState("");
  const [presetName, setPresetName] = useState("");
  const [presetFormats, setPresetFormats] = useState([]);
  const [saveProblems, setSaveProblems] = useState([]);
  const [actionBusy, setActionBusy] = useState("");
  const [confirmation, setConfirmation] = useState(null);
  const requestConfirmation = useCallback((label, message) => new Promise(resolve => {
    setConfirmation({ label, message, resolve });
  }), []);
  const finishConfirmation = (accepted) => {
    confirmation.resolve(accepted);
    setConfirmation(null);
  };
  const [actionNotice, setActionNotice] = useState("");
  const actionNoticeTimerRef = useRef(null);
  const [copiedPlayerIndex, setCopiedPlayerIndex] = useState(null);
  const [catalogTargetIndex, setCatalogTargetIndex] = useState(0);
  const [editorPlayerCount, setEditorPlayerCount] = useState(1);

  const handleTextChange = useCallback((index, value) => {
    setSaveProblems([]);
    setTexts((prev) => {
      const next = [...prev];
      next[index] = value;
      return next;
    });
  }, []);

  const cardCounts = useMemo(
    () => texts.map((t) => parseDeckList(t).length),
    [texts]
  );
  const sideboardCounts = useMemo(
    () => texts.map((t) => parseSideboardList(t).length),
    [texts]
  );
  const commanderCounts = useMemo(
    () => texts.map((t) => parseCommanderSection(t).length),
    [texts]
  );
  const totalCards = cardCounts.reduce((a, b) => a + b, 0);
  const playerCountModes = PLAYER_COUNT_MODES[usesCommanders(format) ? MATCH_FORMAT_COMMANDER : format] || PLAYER_COUNT_MODES[MATCH_FORMAT_NORMAL];
  const maxPlayerCount = vsAi ? 2 : playerCountModes[playerCountModes.length - 1];
  const visiblePlayerCount = vsAi ? 2 : Math.min(editorPlayerCount, maxPlayerCount);
  const visiblePlayers = useMemo(() => players.slice(0, visiblePlayerCount), [players, visiblePlayerCount]);
  const targetIndex = Math.min(catalogTargetIndex, Math.max(0, visiblePlayerCount - 1));
  const targetPlayer = visiblePlayers[targetIndex] || null;
  const targetPlayerName = targetPlayer?.name || "";
  const yourSlot = vsAi && targetIndex === 0;
  const copyLabel = yourSlot ? ui("Copy your MTGO list") : ui("Copy {0}'s MTGO list", { 0: targetPlayerName });
  const clearLabel = yourSlot ? ui("Clear your deck") : ui("Clear {0}'s deck", { 0: targetPlayerName });

  const showActionNotice = useCallback((message) => {
    setActionNotice(String(message || ""));
    if (actionNoticeTimerRef.current) window.clearTimeout(actionNoticeTimerRef.current);
    actionNoticeTimerRef.current = window.setTimeout(() => {
      setActionNotice("");
      actionNoticeTimerRef.current = null;
    }, 1800);
  }, []);

  useEffect(() => () => {
    if (actionNoticeTimerRef.current) window.clearTimeout(actionNoticeTimerRef.current);
  }, []);

  const selectedPreset = useMemo(
    () =>
      savedPresets.find(
        (preset) => preset.name === selectedPresetName
      ) || null,
    [savedPresets, selectedPresetName]
  );

  const handleApplySavedPreset = () => {
    if (!selectedPreset) return;
    const nextTexts = fitTextsToPlayers(players, selectedPreset.texts);
    if (vsAi && nextTexts.filter(Boolean).length === 1) {
      handleCatalogSelect({ deckText: nextTexts.find(Boolean), deckName: selectedPreset.name });
      return;
    }
    const nextCount = editorCountForTexts(playerCountModes, nextTexts);
    setTexts(nextTexts);
    setDeckLabels(nextTexts.map((text) => String(text || "").trim() ? selectedPreset.name : ""));
    setEditorPlayerCount(nextCount);
    setPresetFormats(selectedPreset.formats || []);
    const nextEmptyIndex = nextTexts.findIndex((text) => !String(text || "").trim());
    setCatalogTargetIndex(nextEmptyIndex >= 0 ? Math.min(nextEmptyIndex, Math.max(0, nextCount - 1)) : 0);
    showActionNotice(ui("Deck loaded into {0}", { 0: players[nextEmptyIndex >= 0 ? nextEmptyIndex : 0]?.name || ui("the editor") }));
  };

  const saveCurrentPreset = useCallback(async (requestedName) => {
    const normalizedPresetName = String(requestedName || "").trim();
    if (!normalizedPresetName) {
      setStatus(ui("Choose a name to save this deck."));
      return false;
    }
    if (!presetFormats.length) {
      setStatus(ui("Choose at least one format to save this deck."));
      return false;
    }

    // Every deck in the configuration must be legal in every chosen format.
    let catalog;
    try {
      catalog = await loadFormatCatalog();
    } catch (error) {
      setStatus(error?.message || ui("Card legality catalog unavailable."));
      return false;
    }
    const problems = deckFormatProblems(presetFormats, texts
      .map((text, index) => ({ index, deck: parseDeckList(text), commanders: parseCommanderSection(text), sideboard: parseSideboardList(text) }))
      .filter(({ deck, commanders }) => deck.length || commanders.length), catalog);
    setSaveProblems(problems);
    if (problems.length) {
      setStatus(ui("This deck is not legal in every chosen format."));
      return false;
    }

    const existingPreset = await findSavedDeckPreset(normalizedPresetName);
    const nextTexts = fitTextsToPlayers(players, texts);
    const shouldConfirmOverride =
      existingPreset && !samePresetTexts(existingPreset.texts, nextTexts);
    if (
      shouldConfirmOverride
      && !await requestConfirmation(ui("Replace deck"), ui('Saving will replace the deck named "{0}".', { 0: existingPreset.name }))
    ) {
      return false;
    }

    const saveResult = await saveSavedDeckPreset(normalizedPresetName, nextTexts, players.map((player) => player.name), presetFormats);
    if (saveResult.saved) {
      setSavedPresets(saveResult.entries);
      setSelectedPresetName(saveResult.entry.name);
      setStatus(
        saveResult.replaced
          ? ui('Updated saved deck "{0}"', { 0: saveResult.entry.name })
          : ui('Saved deck "{0}"', { 0: saveResult.entry.name })
      );
      showActionNotice(saveResult.replaced ? ui("Saved deck updated") : ui("Deck saved"));
      return true;
    }
    setStatus(ui("Could not save this deck. Check that browser storage is available and try again."));
    return false;
  }, [players, presetFormats, requestConfirmation, setSavedPresets, setStatus, showActionNotice, texts, ui]);

  const handleSavePreset = useCallback(async () => {
    if (await saveCurrentPreset(presetName)) setPresetName("");
  }, [presetName, saveCurrentPreset]);

  const togglePresetFormat = useCallback((format) => {
    setSaveProblems([]);
    setPresetFormats((current) => current.includes(format)
      ? current.filter((entry) => entry !== format)
      : Object.keys(PUBLIC_FORMATS).filter((entry) => entry === format || current.includes(entry)));
  }, []);

  const handleClearPlayer = useCallback((playerIndex) => {
    setTexts((current) => {
      const next = [...current];
      next[playerIndex] = "";
      return next;
    });
    setDeckLabels((current) => {
      const next = [...current];
      next[playerIndex] = "";
      return next;
    });
    setCopiedPlayerIndex((current) => current === playerIndex ? null : current);
    setCatalogTargetIndex(playerIndex);
    showActionNotice(vsAi ? ui("Deck cleared") : ui("Removed {0}'s deck from the editor", { 0: players[playerIndex]?.name || ui("player") }));
  }, [players, showActionNotice, ui, vsAi]);

  const handleEditorPlayerCountChange = useCallback((count) => {
    setEditorPlayerCount(count);
    setCatalogTargetIndex((current) => Math.min(current, Math.max(0, count - 1)));
  }, []);

  // The catalog's format dropdown decides the match: Commander decks start a
  // Commander game (up to x4), every other format plays Normal.
  const handleFormatChange = useCallback((catalogFormat) => {
    // Pauper EDH keeps its own id so the goldfish starts with its life total
    // and commander rules; every other commander catalog plays Commander.
    const nextFormat = vsAi ? catalogFormat : catalogFormat === "paupercommander" ? catalogFormat
      : usesCommanders(catalogFormat) ? MATCH_FORMAT_COMMANDER : MATCH_FORMAT_NORMAL;
    const modes = PLAYER_COUNT_MODES[usesCommanders(nextFormat) ? MATCH_FORMAT_COMMANDER : nextFormat] || PLAYER_COUNT_MODES[MATCH_FORMAT_NORMAL];
    const nextMax = modes[modes.length - 1];
    setFormat(nextFormat);
    setEditorPlayerCount((current) => Math.min(current, nextMax));
    setCatalogTargetIndex((current) => Math.min(current, Math.max(0, nextMax - 1)));
  }, [vsAi]);

  const handleCopyMtgo = useCallback(async (playerIndex = catalogTargetIndex) => {
    const text = String(texts[playerIndex] || "").trim();
    if (!text) {
      setStatus(ui("There is no deck to copy."));
      return;
    }

    try {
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
      setCopiedPlayerIndex(playerIndex);
      window.setTimeout(() => setCopiedPlayerIndex((current) => current === playerIndex ? null : current), 900);
      showActionNotice(ui("MTGO list copied"));
    } catch {
      setStatus(ui("Could not copy the deck."));
    }
  }, [catalogTargetIndex, setStatus, showActionNotice, texts, ui]);

  const runAction = useCallback((key, action) => {
    if (actionBusy) return;
    setActionBusy(key);
    let result;
    try {
      result = action();
    } catch (error) {
      setStatus(error?.message || ui("Could not complete the action."));
      setActionBusy("");
      return;
    }
    Promise.resolve(result)
      .catch((error) => setStatus(error?.message || ui("Could not complete the action.")))
      .finally(() => {
        window.setTimeout(() => setActionBusy((current) => current === key ? "" : current), 180);
      });
  }, [actionBusy, setStatus, ui]);

  const handleCatalogSelect = useCallback(({ deckText, commanderText, deckName, name, archetype }) => {
    const target = visiblePlayers.length ? Math.min(catalogTargetIndex, visiblePlayers.length - 1) : 0;
    const importedText = [stripDeckHeader(deckText), ...(commanderText ? ["Commander", commanderText] : [])].join("\n\n");
    const importedName = String(deckName || name || archetype || "").trim();
    const nextTexts = [...texts];
    nextTexts[target] = importedText;
    handleTextChange(target, importedText);
    if (importedName) {
      setDeckLabels((current) => {
        const next = [...current];
        next[target] = importedName;
        return next;
      });
    }

    const findEmptyPlayer = (count) => players.slice(0, count).findIndex((_, index) => !String(nextTexts[index] || "").trim());
    let nextCount = visiblePlayerCount;
    let nextIndex = findEmptyPlayer(nextCount);
    if (nextIndex < 0 && nextCount < maxPlayerCount) {
      nextCount = playerCountModes.find((count) => count > nextCount) || maxPlayerCount;
      nextIndex = findEmptyPlayer(nextCount);
    }
    setEditorPlayerCount(nextCount);
    setCatalogTargetIndex(nextIndex >= 0 ? nextIndex : (target + 1) % Math.max(1, nextCount));
    showActionNotice(vsAi && target === 0 ? ui("Your deck is ready") : ui("Deck loaded into {0}", { 0: players[target]?.name || ui("the editor") }));
  }, [catalogTargetIndex, handleTextChange, maxPlayerCount, playerCountModes, players, showActionNotice, texts, ui, visiblePlayerCount, visiblePlayers.length, vsAi]);

  const handleDeleteSavedPreset = useCallback(async () => {
    if (!selectedPreset) return;
    if (!await requestConfirmation(ui("Delete"), ui('Delete saved deck "{0}"?', { 0: selectedPreset.name }))) return;
    setSavedPresets(await removeSavedDeckPreset(selectedPreset.name));
    setSelectedPresetName("");
    setStatus(ui('Deleted saved deck "{0}"', { 0: selectedPreset.name }));
    showActionNotice(ui("Saved deck deleted"));
  }, [requestConfirmation, selectedPreset, setSavedPresets, setStatus, showActionNotice, ui]);

  const handleTestInGame = useCallback(() => {
    const decks = texts.map(parseDeckList);
    const sideboards = texts.map(parseSideboardList);
    const stickerSheets = texts.map(parseStickerList);
    const commanders = texts.map(parseCommanderSection);
    if (vsAi) {
      if (!decks[0].length || (texts[1].trim() && !decks[1].length)) {
        showActionNotice(ui("Choose a deck for yourself and a valid opponent list, or leave the AI slot empty."));
        return false;
      }
      if (!decks[1].length) {
        for (const lists of [decks, sideboards, stickerSheets, commanders]) lists[1] = [...lists[0]];
      }
      if (usesCommanders(format) && commanders.some(list => !list.length)) {
        showActionNotice(ui("Each deck needs a Commander section."));
        return false;
      }
      return onTestDecks?.({
        format, decks, sideboards, stickerSheets, commanders,
        playerCount: 2, perspectivePlayerIndex: 0, vsAi: true,
        aiDifficulty,
        startingPlayer: firstPlayer === "random" ? undefined : Number(firstPlayer),
      });
    }
    if (!decks.some((deck) => deck.length > 0)) {
      setStatus(ui("Paste at least one deck to test it in a game."));
      return false;
    }
    if (usesCommanders(format) && !commanders.some((list, index) => list.length > 0 && decks[index].length > 0)) {
      setStatus(ui("Add a Commander section to at least one deck."));
      return false;
    }
    // The x1/x2/x4 selector is the source of truth for the match size. Empty
    // slots are intentional: the engine can preserve the bot/demo deck for
    // those players, while slicing by filled decks silently dropped them.
    const playerCount = Math.max(2, Math.min(4, visiblePlayerCount));
    const perspectivePlayerIndex = Math.max(0, decks.findIndex((deck) => deck.length > 0));
    const playerDecks = decks.slice(0, playerCount);
    const playerSideboards = sideboards.slice(0, playerCount);
    return onTestDecks?.({
      format,
      decks: playerDecks,
      sideboards: playerSideboards,
      stickerSheets: stickerSheets.slice(0, playerCount),
      commanders: commanders.slice(0, playerCount),
      playerCount,
      perspectivePlayerIndex,
      preserveMissingDecks: true,
      allowPartialDecks: true,
    });
  }, [aiDifficulty, firstPlayer, format, onTestDecks, setStatus, showActionNotice, texts, ui, visiblePlayerCount, vsAi]);

  return (
    <main
      className={embedded
        ? "deck-loading-screen deck-loading-screen--embedded relative flex min-h-0 flex-1 flex-col overflow-y-auto bg-[var(--flat-bg)] p-2 lg:overflow-hidden"
        : "setup-screen deck-loading-screen relative flex h-full min-h-0 flex-col overflow-y-auto bg-[var(--flat-bg)] p-3 pb-24 lg:overflow-hidden lg:pb-3"}
    >
      {confirmation && (
        <Sheet open onOpenChange={open => { if (!open) finishConfirmation(false); }}>
          <SheetContent side="center" role="alertdialog" className="max-w-sm p-0" showCloseButton={false}>
            <SheetHeader>
              <SheetTitle>{confirmation.label}</SheetTitle>
              <SheetDescription>{confirmation.message}</SheetDescription>
            </SheetHeader>
            <div className="flex justify-end gap-2 p-4">
              <Button variant="secondary" onClick={() => finishConfirmation(false)}>{ui("Cancel")}</Button>
              <Button variant="destructive" onClick={() => finishConfirmation(true)}>{confirmation.label}</Button>
            </div>
          </SheetContent>
        </Sheet>
      )}
      {actionNotice ? (
        <div className="pointer-events-none sticky top-0 z-30 flex justify-end" role="status" aria-live="polite">
          <div className="bg-[var(--flat-gold)] px-3 py-1.5 text-[11px] font-bold text-[var(--flat-ink)] shadow-lg">
            {actionNotice}
          </div>
        </div>
      ) : null}
      <div className={`flex shrink-0 flex-wrap items-center justify-between gap-3 ${embedded ? "mb-2" : "mb-3 pb-3"}`}>
        <div className="min-w-0">
          {embedded ? null : <h1 className="text-[18px] font-bold text-[var(--flat-ink)]">{ui("Goldfish")}</h1>}
          <div className={`text-[12px] font-semibold text-[var(--flat-ink-soft)] ${embedded ? "" : "mt-1"}`}>{vsAi
            ? ui("Choose your deck, then pick one for AI. Leave its slot empty to play a mirror match.")
            : ui("Select decks from the catalog or paste lists to assign them to players.")}</div>
        </div>
      </div>

      <section
        className="mb-2 flex flex-col gap-2 lg:min-h-0 lg:flex-1 lg:flex-row"
        aria-label={ui("Deck catalog and player decks")}
        data-deck-workspace=""
      >
        <div className="flex min-h-[360px] min-w-0 flex-col bg-[var(--flat-panel)] p-2.5 lg:min-h-0 lg:w-[67%] lg:shrink-0">
          <CompetitiveDeckBrowser
            onFormatChange={handleFormatChange}
            onSelect={handleCatalogSelect}
            targetName={targetPlayerName}
            savedDecks={savedPresets}
          />
        </div>

        <div className="flex min-w-0 flex-col gap-2 bg-[var(--flat-panel)] p-2.5 lg:min-h-0 lg:flex-1">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <h2 className="text-[12px] font-bold text-[var(--flat-ink-bright)]" title={ui("Pick a player and assign their deck. You can paste a list, use a catalog deck, or import from MTGO.")}>{ui("Players / deck assignment")}</h2>
            {vsAi ? (
              <div className="flex flex-wrap items-center gap-3 text-[12px] text-[var(--flat-ink-soft)]">
                <label className="flex items-center gap-2">
                  {ui("Opponent AI")}
                  <select className="rounded-sm bg-[var(--flat-inset)] px-2 py-1 text-[var(--flat-ink)]" value={aiDifficulty} onChange={event => setAiDifficulty(event.target.value)}>
                    {DUEL_AI_OPTIONS.map(([value, name, style]) => (
                      <option key={value} value={value}>{style ? `${name} · ${ui(style)}` : name}</option>
                    ))}
                  </select>
                </label>
                <label className="flex items-center gap-2">
                  {ui("First turn")}
                  <select className="rounded-sm bg-[var(--flat-inset)] px-2 py-1 text-[var(--flat-ink)]" value={firstPlayer} onChange={event => setFirstPlayer(event.target.value)}>
                    <option value="random">{ui("Random")}</option>
                    <option value="0">{ui("You")}</option>
                    <option value="1">{ui("AI")}</option>
                  </select>
                </label>
              </div>
            ) : <div className="flex flex-wrap items-center gap-1.5" aria-label={ui("Number of players to edit")}>
              <span className="text-[10px] uppercase tracking-wide text-[var(--flat-ink-mute)]">{ui("Players")}</span>
              {playerCountModes.map((count) => (
                <button
                  key={count}
                  type="button"
                  className={`rounded-full px-2.5 py-0.5 text-[10px] font-semibold transition-colors ${visiblePlayerCount === count ? "bg-[var(--flat-gold-hover)] text-[var(--flat-ink)]" : "bg-[var(--flat-inset)] text-[var(--flat-ink-mute)] hover:bg-[var(--flat-hover)] hover:text-[var(--flat-ink)]"}`}
                  aria-pressed={visiblePlayerCount === count}
                  onClick={() => handleEditorPlayerCountChange(count)}
                >
                  x{count}
                </button>
              ))}
            </div>}
          </div>
          <div className="flex flex-wrap gap-1" aria-label={ui("Players")} data-player-tabs="">
              {visiblePlayers.map((player, index) => {
                const isTarget = index === targetIndex;
                return (
                  <button
                    key={player.id}
                    type="button"
                    className={`flex items-center gap-1.5 rounded-sm px-2.5 py-1.5 text-[11px] font-bold transition-colors ${isTarget
                      ? "bg-[var(--flat-gold)] text-[var(--flat-ink)]"
                      : "bg-[var(--flat-inset)] text-[var(--flat-ink-mute)] hover:bg-[var(--flat-hover)] hover:text-[var(--flat-ink)]"}`}
                    aria-pressed={isTarget}
                    data-player-tab={index}
                    onClick={() => setCatalogTargetIndex(index)}
                  >
                    <svg viewBox="0 0 20 20" className="h-3.5 w-3.5" aria-hidden="true"><circle cx="10" cy="7" r="3.2" fill="none" stroke="currentColor" strokeWidth="1.5" /><path d="M4.5 16.5a5.5 5.5 0 0 1 11 0" fill="none" stroke="currentColor" strokeLinecap="round" strokeWidth="1.5" /></svg>
                    <span className="max-w-[9ch] truncate">{player.name}</span>
                    {vsAi && deckLabels[index] && (
                      <span className="max-w-[11ch] truncate text-[10px] font-normal normal-case" title={deckLabels[index]}>{deckLabels[index]}</span>
                    )}
                    {cardCounts[index] > 0 ? <span className="text-[var(--flat-ink-bright)]" aria-hidden="true">•</span> : null}
                  </button>
                );
              })}
          </div>

          {targetPlayer ? (
            <div className="flex min-h-0 flex-1 flex-col gap-2 bg-[var(--flat-inset)] p-2.5" data-player-panel={targetIndex}>
              <div className="flex items-center justify-between gap-2">
                <div className="min-w-0 flex-1">
                  <div className="flex min-w-0 items-baseline gap-2">
                    <span className="min-w-0 truncate text-[13px] font-bold text-[var(--flat-ink)]" title={deckLabels[targetIndex] || undefined}>{deckLabels[targetIndex] || (cardCounts[targetIndex] ? ui("Custom deck") : vsAi && targetIndex === 1 ? ui("Mirror your deck") : ui("No deck assigned"))}</span>
                    <span className="sr-only">{targetPlayer.name}</span>
                  </div>
                  <div className="whitespace-nowrap text-[11px] font-semibold text-[var(--flat-ink-mute)]">
                      <span className="text-[var(--flat-ink)]">{cardCounts[targetIndex]}</span> {ui("main")}
                      <span className="mx-1 text-[var(--flat-ink-mute)]">/</span>
                      <span className="text-[var(--flat-ink)]">{sideboardCounts[targetIndex]}</span> {ui("sideboard")}
                      {usesCommanders(format) ? (
                        <>
                          <span className="mx-1 text-[var(--flat-ink-mute)]">/</span>
                          <span className="text-[var(--flat-ink)]">{commanderCounts[targetIndex]}</span> {ui("commander")}
                        </>
                      ) : null}
                  </div>
                </div>
                <div className="flex shrink-0 gap-1.5">
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    className="h-7 rounded-sm px-2 text-[10px] font-bold flat-button"
                    disabled={cardCounts[targetIndex] === 0 || Boolean(actionBusy)}
                    onClick={() => runAction(`copy-${targetIndex}`, () => handleCopyMtgo(targetIndex))}
                    title={copyLabel}
                    aria-label={copyLabel}
                  >
                    <svg viewBox="0 0 20 20" className="mr-1 h-3.5 w-3.5" aria-hidden="true"><rect x="6.5" y="6.5" width="9" height="10" rx="1.5" fill="none" stroke="currentColor" strokeWidth="1.4" /><path d="M13 6.5V4.8A1.3 1.3 0 0 0 11.7 3.5H5A1.5 1.5 0 0 0 3.5 5v8A1.3 1.3 0 0 0 4.8 14.3h1.7" fill="none" stroke="currentColor" strokeLinecap="round" strokeWidth="1.4" /></svg>
                    {actionBusy === `copy-${targetIndex}` ? <ActionSpinner /> : copiedPlayerIndex === targetIndex ? ui("Copied") : ui("Copy")}
                  </Button>
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    className="h-7 rounded-sm px-2 text-[10px] font-bold flat-button"
                    disabled={cardCounts[targetIndex] === 0 || Boolean(actionBusy)}
                    onClick={() => handleClearPlayer(targetIndex)}
                    title={clearLabel}
                    aria-label={clearLabel}
                  >
                    <svg viewBox="0 0 20 20" className="mr-1 h-3.5 w-3.5" aria-hidden="true"><path d="M5 6.5h10M8 6.5V5h4v1.5M6.5 6.5 7 16h6l.5-9.5" fill="none" stroke="currentColor" strokeLinecap="round" strokeWidth="1.4" /></svg>
                    {ui("Clear")}
                  </Button>
                </div>
              </div>

              <PreservingTextarea
                aria-label={yourSlot ? ui("Your decklist") : ui("{0} decklist", { 0: targetPlayer.name })}
                spellCheck={false}
                className="min-h-[240px] w-full flex-1 resize-none bg-[var(--flat-well)] p-2.5 text-[13px] leading-snug text-[var(--flat-ink)] outline-none transition-colors placeholder:text-[var(--flat-ink-mute)] focus:bg-[var(--flat-well-focus)] focus-visible:ring-1 focus-visible:ring-[var(--flat-ink-bright)]/35"
                placeholder={vsAi ? (yourSlot ? ui("Paste your decklist here") : ui("Paste a decklist or leave empty to mirror your deck")) : stripDeckHeader(ui("Paste {0}'s list...\n\nDeck\n4 Lightning Bolt\n2 Counterspell\n20 Island\n\nSideboard\n2 Pyroblast\n1 Tormod's Crypt", { 0: targetPlayer.name }))}
                value={texts[targetIndex] || ""}
                onChange={(event) => handleTextChange(targetIndex, event.target.value)}
              />
            </div>
          ) : null}

          <div className="grid shrink-0 gap-1.5 bg-[var(--flat-inset)] p-2.5">
            <div className="flex flex-wrap items-center gap-1" role="group" aria-label={ui("Formats this deck is legal in")} data-preset-formats="">
              <h3 className="mr-2 text-[11px] font-bold text-[var(--flat-ink-bright)]" title={ui("Save every player's deck as one configuration.")}>{ui("Save configuration")}</h3>
              {Object.values(PUBLIC_FORMATS).map(({ id, label }) => (
                <button
                  key={id}
                  type="button"
                  className={`rounded-full px-2 py-0.5 text-[10px] font-semibold transition-colors ${presetFormats.includes(id) ? "bg-[var(--flat-gold-hover)] text-[var(--flat-ink)]" : "bg-[var(--flat-panel)] text-[var(--flat-ink-mute)] hover:bg-[var(--flat-hover)] hover:text-[var(--flat-ink)]"}`}
                  aria-pressed={presetFormats.includes(id)}
                  data-preset-format={id}
                  onClick={() => togglePresetFormat(id)}
                >{ui(label)}</button>
              ))}
            </div>
            {saveProblems.length ? (
              <ul className="grid max-h-28 gap-0.5 overflow-y-auto text-[11px] text-red-300" data-preset-format-problems="">
                {saveProblems.map(({ format, index, errors }) => (
                  <li key={`${format}:${index}`}>
                    <span className="font-bold">{ui("{0} — {1}:", { 0: players[index]?.name || ui("Player {0}", { 0: index + 1 }), 1: ui(PUBLIC_FORMATS[format]?.label || format) })}</span>{" "}
                    {errors.slice(0, 4).join(" ")}{errors.length > 4 ? ` ${ui("(+{0} more)", { 0: errors.length - 4 })}` : ""}
                  </li>
                ))}
              </ul>
            ) : null}
            <div className="flex min-w-0 items-center gap-2">
            <input
              className={`${fieldClass} min-w-0 flex-1 py-1.5 text-[11px]`}
              placeholder={ui("Configuration name…")}
              value={presetName}
              onChange={(event) => setPresetName(event.target.value)}
              aria-label={ui("Name your deck")}
            />
            <Button
              type="button"
              variant="ghost"
              size="sm"
              className="h-8 shrink-0 max-w-[120px] truncate rounded-sm px-3 text-[10px] font-bold flat-button-gold"
              disabled={!presetName.trim() || !presetFormats.length || totalCards === 0 || Boolean(actionBusy)}
              title={presetFormats.length ? undefined : ui("Choose at least one format to save this deck.")}
              onClick={() => runAction("saved-save", handleSavePreset)}
            >{actionBusy === "saved-save" ? <ActionSpinner /> : ui("Save")}</Button>
            </div>
          </div>
        </div>
      </section>

      <div className={`flex shrink-0 flex-wrap items-center justify-end gap-2 pt-2 ${embedded ? "" : "pb-4 pr-40 lg:pb-0"}`}>
        {savedPresets.length ? (
          <div className="mr-auto flex min-w-0 items-center gap-2">
            <select
              className={`${selectClass} max-w-[240px] py-1.5 text-[11px]`}
              style={selectStyle}
              value={selectedPresetName}
              onChange={(event) => setSelectedPresetName(event.target.value)}
              aria-label={ui("Saved Deck")}
            >
              <option value="">{ui("Select a saved deck")}</option>
              {savedPresets.map((preset) => (
                <option key={preset.name} value={preset.name}>
                  {preset.formats?.length ? `${preset.name} (${preset.formats.map((format) => ui(PUBLIC_FORMATS[format]?.label || format)).join(", ")})` : preset.name}
                </option>
              ))}
            </select>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              className="h-8 max-w-[96px] truncate rounded-sm px-3 text-[10px] font-bold flat-button-gold"
              disabled={!selectedPreset || Boolean(actionBusy)}
              onClick={() => runAction("saved-use", handleApplySavedPreset)}
            >{actionBusy === "saved-use" ? <ActionSpinner /> : ui("Use")}</Button>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              className="h-8 max-w-[96px] truncate rounded-sm px-3 text-[10px] font-bold flat-button"
              disabled={!selectedPreset || Boolean(actionBusy)}
              onClick={() => runAction("saved-delete", handleDeleteSavedPreset)}
            >{actionBusy === "saved-delete" ? <ActionSpinner /> : ui("Delete")}</Button>
          </div>
        ) : null}
        <Button
          type="button"
          variant="ghost"
          size="sm"
          className="h-10 rounded-sm px-5 text-[12px] font-bold flat-button-primary"
          disabled={Boolean(actionBusy) || (vsAi && !cardCounts[0])}
          onClick={() => runAction("test", handleTestInGame)}
        >{actionBusy === "test" ? <ActionSpinner /> : vsAi ? ui("Start duel") : ui("Build lobby")}</Button>
        <Button
          type="button"
          variant="ghost"
          size="sm"
          className="h-10 rounded-sm px-4 text-[12px] font-bold flat-button-gold"
          disabled={Boolean(actionBusy)}
          onClick={onCancel}
        >{ui("Cancel")}</Button>
      </div>
    </main>
  );
}
