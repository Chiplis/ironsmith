import { registerCustomCardAssets } from '@/lib/custom-card-assets';
import { randomUUID } from '@/lib/random-uuid';
import { prepareSetCard, setMechanics, setSubtypes } from '@/lib/set-workspace';
import { saveCommunityItem } from '@/lib/community-library';
import { claimBuildSession, releaseBuildSession, saveBuildSession } from '@/lib/build-session';
import CardLayoutIcon from './CardLayoutIcon';
import CommunityFormatEditor from './CommunityFormatEditor';
import { emptyCommunityFormat, normalizeCommunityFormat } from '@/lib/community-format';
import { normalizeDraftForApi } from "@/lib/custom-card-draft";
import SandboxPanel from "./SandboxPanel";
import BuildLibrary from "./BuildLibrary";
import { CUSTOM_SUBTYPES_CHANGED } from "@/lib/custom-subtypes";
import CardFaceEditor from "./CardFaceEditor";
import { DropdownMenu } from "radix-ui";
import BuildCardSearch from "./BuildCardSearch";
import CardPrintingStage from "./CardPrintingStage";
import {
  isDefaultCardPresentation,
  normalizeCardPresentation,
  setCardPresentation,
  snapshotStableIds,
} from "@/lib/card-glint/printing-choices.mjs";
import { customCardImageUrl } from "@/lib/custom-card-assets";
import { tokenKey } from "@/lib/custom-tokens";
import { CUSTOM_TOKENS_CHANGED, deleteCustomToken, listCustomTokens, saveCustomCard, saveCustomToken, previewCustomDraft, prepareCustomDraftForCreation } from "@/lib/custom-card-library";
import useUiText from "@/i18n/useUiText";
import { cloneElement, isValidElement, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ChevronDown, CircleCheck, CircleHelp, Copy, Layers, Plus, RefreshCw, SlidersHorizontal, Undo2 } from "lucide-react";

import { useGame } from "@/context/GameContext";
import { cn } from "@/lib/utils";
import { copyTextToClipboard } from "@/lib/clipboard";
import { hideEmptyDefinitionFields } from "@/lib/compiled-definition-display";
import {
  fetchCardBuildDraft,
  customCardArtUrl,
  resolveScryfallImageUrl,
  resolveScryfallPrintingMetadata,
  setCustomCardCounterOverrides,
  setCompiledCardNames,
  setCustomCardArtUrls,
} from "@/lib/scryfall";
import { counterDisplayLabel } from "@/lib/mana-assets";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { Slider } from "@/components/ui/slider";
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetTitle,
} from "@/components/ui/sheet";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";

const ZONE_OPTIONS = [
  ["battlefield", "Battlefield"],
  ["hand", "Hand"],
  ["graveyard", "Graveyard"],
  ["exile", "Exile"],
  ["library", "Library"],
  ["command", "Command"],
];
const LAYOUT_OPTIONS = [
  { value: "single", label: "Single" },
  { value: "transform", label: "Double-Faced" },
  { value: "modal_dfc", label: "Modal Double-Faced" },
  { value: "flip", label: "Flip" },
  { value: "split", label: "Split" },
  { value: "adventure", label: "Adventure" },
  { value: "omen", label: "Omen" },
  { value: "prepare", label: "Prepared" },
  { value: "room", label: "Room" },
  { value: "aftermath", label: "Aftermath" },
  { value: "meld", label: "Meld" },
];

function blankFace(label = "Custom Card") {
  return {
    name: label,
    manaCost: "",
    colorIndicator: [],
    supertypes: [],
    cardTypes: ["Creature"],
    subtypes: [],
    oracleText: "",
    artUrl: "",
    power: "2",
    toughness: "2",
    loyalty: "",
    defense: "",
  };
}

function blankDraft() {
  return {
    layout: "single",
    hasFuse: false,
    faces: [{ ...blankFace(), manaCost: "{B/P}" }],
    presentation: normalizeCardPresentation(),
  };
}

// Printing choices alone never turn a catalog card into a custom compile.
function rulesSnapshot(draft) {
  return JSON.stringify({ ...draft, presentation: undefined });
}

// Keep this list aligned with the engine's CounterType enum. The showcase
// uses direct counter seeding, so it can inspect every supported badge without
// changing card rules or requiring a bespoke oracle-text sentence per type.
const COUNTER_SHOWCASE_COUNTER_KINDS = [
  "Plus One Plus One", "Minus One Minus One", "+1/+0", "+0/+1", "+1/+2", "+2/+2",
  "-0/-1", "-0/-2", "-2/-1", "-2/-2", "Deathtouch", "Decayed", "Double Strike",
  "First Strike", "Flying", "Haste", "Hexproof", "Indestructible", "Lifelink", "Menace",
  "Reach", "Trample", "Vigilance", "Loyalty", "Charge", "Age", "Aim", "Arrow",
  "Awakening", "Blood", "Brain", "Bounty", "Brick", "Corpse", "Credit", "Crystal",
  "Cube", "Currency", "Death", "Defense", "Depletion", "Despair", "Devotion", "Divinity",
  "Doom", "Dream", "Echo", "Egg", "Energy", "Enlightened", "Eon", "Experience",
  "Eyeball", "Fade", "Fate", "Feather", "Filibuster", "Finality", "Flame", "Flood",
  "Foreshadow", "Fungus", "Fuse", "Gem", "Glyph", "Gold", "Growth", "Hatchling",
  "Healing", "Hit", "Hoofprint", "Hour", "Hunger", "Ice", "Incarnation", "Infection",
  "Intervention", "Isolation", "Javelin", "Ki", "Keyword", "Knowledge", "Level", "Lore",
  "Luck", "Magnet", "Manifestation", "Mannequin", "Matrix", "Mine", "Mining", "Mire",
  "Music", "Muster", "Net", "Night", "Oil", "Omen", "Ore", "Page", "Pain",
  "Paralyzation", "Petal", "Petrification", "Phylactery", "Pin", "Plague", "Plot", "Polyp",
  "Poison", "Pressure", "Prey", "Pupa", "Quest", "Rad", "Scream", "Shield", "Silver",
  "Sleep", "Slime", "Slumber", "Soot", "Soul", "Spore", "Storage", "Strife", "Study",
  "Stun", "Void", "Task", "Theft", "Tide", "Time", "Tower", "Training", "Trap",
  "Treasure", "Unity", "Velocity", "Verse", "Vitality", "Volatile", "Voyage", "Wage",
  "Winch", "Wind", "Wish",
];

function counterShowcaseLabel(kind) {
  return counterDisplayLabel(kind)
    || String(kind).replace(/([a-z])([A-Z])/g, "$1 $2").toLowerCase();
}

const COUNTER_SHOWCASE_PRESETS = COUNTER_SHOWCASE_COUNTER_KINDS.map((kind, index) => {
  const label = counterShowcaseLabel(kind);
  const slug = label.replace(/[^a-z0-9]+/gi, "-").replace(/^-|-$/g, "").toLowerCase();
  return {
    id: `counter-showcase-${index}-${slug}`,
    label,
    counter: { kind, amount: 1 },
    name: `Counter Showcase — ${label}`,
    cardTypes: ["Artifact"],
    oracleText: "",
  };
});

// A presentation-only mixed stack exercises the UI aggregation path without
// changing engine rules. The engine seeds the first source so the card is a
// real compiled object; the UI override supplies the complete source list for
// this visual lab card (4 × +1/+1, 1 × +1/+0, 1 × -1/-1 => net +4/+3).
const COUNTER_SHOWCASE_MIXED_PRESET = {
  id: "counter-showcase-mixed-power-toughness",
  label: "Mixed P/T (+4/+3)",
  counter: { kind: "Plus One Plus One", amount: 4 },
  overrideCounters: [
    { kind: "Plus One Plus One", amount: 4 },
    { kind: "+1/+0", amount: 1 },
    { kind: "Minus One Minus One", amount: 1 },
  ],
  name: "Mixed P/T Counters +4/+3",
  cardTypes: ["Artifact"],
  // Keep the engine-facing text empty: this card is a visual fixture and the
  // descriptive breakdown lives in the UI-only override below.
  oracleText: "",
};

const COUNTER_SHOWCASE_THREE_THREE_PRESET = {
  id: "counter-showcase-net-three-three",
  label: "Net P/T (+3/3)",
  counter: { kind: "Minus One Minus One", amount: 1 },
  overrideCounters: [
    { kind: "Minus One Minus One", amount: 1 },
    { kind: "+2/+2", amount: 2 },
  ],
  name: "Combined P/T Counters +3/+3",
  cardTypes: ["Artifact"],
  oracleText: "",
};

const COUNTER_SHOWCASE_POSITIVE_STACK_PRESET = {
  id: "counter-showcase-positive-stack",
  label: "Positive P/T (+5/5)",
  counter: { kind: "Plus One Plus One", amount: 1 },
  overrideCounters: [
    { kind: "Plus One Plus One", amount: 1 },
    { kind: "+2/+2", amount: 2 },
  ],
  name: "Stacked P/T Counters +5/+5",
  cardTypes: ["Artifact"],
  oracleText: "",
};

// A real creature fixture makes it possible to verify the complete battlefield
// treatment in one click: the card is printed 0/0, enters with a fractional
// +1/+1 counter, and therefore renders its base attack/defense beside the
// separate counter chip instead of misleadingly looking like a 1/1 base card.
// The counter is seeded directly by the counter showcase path so this remains a
// deterministic visual test even when trigger execution is disabled.
const COUNTER_SHOWCASE_CREATURE_PRESET = {
  id: "counter-showcase-creature-plus-one-plus-one",
  label: "Creature 0/0 +1/+1 (1/1)",
  counter: { kind: "Plus One Plus One", amount: 1 },
  name: "Creature Base 0/0 with +1/+1 Counter",
  cardTypes: ["Creature"],
  subtypes: ["Mutant"],
  oracleText: "This creature enters with a +1/+1 counter on it.",
  power: "0",
  toughness: "0",
};

const COUNTER_SHOWCASE_PRESET_LIST = [
  COUNTER_SHOWCASE_CREATURE_PRESET,
  ...COUNTER_SHOWCASE_PRESETS,
  COUNTER_SHOWCASE_MIXED_PRESET,
  COUNTER_SHOWCASE_THREE_THREE_PRESET,
  COUNTER_SHOWCASE_POSITIVE_STACK_PRESET,
];

function counterShowcaseDraft(preset) {
  const face = blankFace(preset.name);
  return {
    layout: "single",
    hasFuse: false,
    faces: [{
      ...face,
      name: preset.name,
      cardTypes: [...preset.cardTypes],
      subtypes: [...(preset.subtypes || [])],
      oracleText: preset.oracleText,
      power: preset.power || "",
      toughness: preset.toughness || "",
    }],
  };
}

function cloneDraft(draft) {
  return {
    ...structuredClone(draft || {}),
    enforceFilterClaims: draft?.enforceFilterClaims !== false,
    enforceLineClaims: draft?.enforceLineClaims !== false,
    customMechanics: structuredClone(draft?.customMechanics || []),
    customSubtypes: structuredClone(draft?.customSubtypes || []),
    ...(draft?.customTokens?.length ? { customTokens: structuredClone(draft.customTokens) } : {}),
    ...(draft?.token === true ? { token: true } : {}),
    layout: draft?.faces?.length === 2 && draft.faces[1]?.subtypes?.includes("Omen") ? "omen" : draft?.faces?.length === 2 && draft.faces[1]?.subtypes?.includes("Adventure") ? "adventure" : (draft?.layout === "transform_like" ? (["transform", "battle"].includes(draft.frameLayout) ? "transform" : "modal_dfc") : draft?.layout) || "single",
    frameLayout: draft?.frameLayout,
    hasFuse: draft?.hasFuse === true,
    presentation: normalizeCardPresentation(draft?.presentation),
    faces: Array.isArray(draft?.faces)
      ? draft.faces.map((face) => ({
        ...structuredClone(face),
        name: face?.name || "",
        manaCost: face?.manaCost || "",
        colorIndicator: Array.isArray(face?.colorIndicator) ? [...face.colorIndicator] : [],
        supertypes: Array.isArray(face?.supertypes) ? [...face.supertypes] : [],
        cardTypes: Array.isArray(face?.cardTypes) ? [...face.cardTypes] : [],
        subtypes: Array.isArray(face?.subtypes) ? [...face.subtypes] : [],
        oracleText: face?.oracleText || "",
        artUrl: face?.artUrl || customCardArtUrl(face?.name),
        artSourceUrl: face?.artSourceUrl || "",
        artCrop: face?.artCrop ? { ...face.artCrop } : null,
        power: face?.power || "",
        toughness: face?.toughness || "",
        loyalty: face?.loyalty != null ? String(face.loyalty) : "",
        defense: face?.defense != null ? String(face.defense) : "",
      }))
      : [blankFace()],
  };
}


function faceTabLabel(layout, index) {
  if (["adventure", "omen", "prepare"].includes(layout)) return index === 0 ? "Main Card" : ({ adventure: "Adventure Spell", omen: "Omen Spell", prepare: "Prepared Spell" })[layout];
  if (layout === "flip") return index === 0 ? "Unflipped" : "Flipped";
  if (layout === "meld") return ["First Card", "Second Card", "Meld Result"][index];
  if (["split", "room", "aftermath"].includes(layout)) return index === 0 ? "Left Half" : "Right Half";
  if (["transform_like", "transform", "modal_dfc"].includes(layout)) return index === 0 ? "Front Face" : "Back Face";
  return "Card";
}

function toggleChoice(values, item) {
  return values.includes(item)
    ? values.filter((value) => value !== item)
    : [...values, item];
}

function LayoutPicker({ value, onChange }) {
  const ui = useUiText();
  const options = LAYOUT_OPTIONS.map(option => ({ ...option, label: ui(option.label) }))
    .sort((a, b) => a.label.localeCompare(b.label));
  return (
    <Select value={value} onValueChange={onChange}>
      <SelectTrigger aria-label={ui("Layout")} className="w-full">
        <SelectValue />
      </SelectTrigger>
      <SelectContent position="popper" className="build-layout-menu z-[18000]">
        {options.map(option => (
          <SelectItem key={option.value} value={option.value} textValue={option.label}>
            <CardLayoutIcon layout={option.value} />
            <span>{option.label}</span>
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}

function CompilePanel({ face, previewError, busy, onOpenMechanic }) {
  const ui = useUiText();
  if (previewError) return <p role="alert" className="card-forge-status--error">{ui(previewError)}</p>;
  if (busy && !face) return <p role="status">{ui("Preparing preview...")}</p>;
  return (
    <section className="card-forge-compile-panel">
      {(face?.customMechanics || []).map(mechanic => (
        <div key={mechanic.keyword} className="card-forge-codeblock" role="note">
          {onOpenMechanic ? <button type="button" className="font-bold underline decoration-dotted underline-offset-4" aria-label={ui('Edit set mechanic {0}', { 0: mechanic.keyword })} onClick={() => onOpenMechanic(mechanic.keyword)}>{mechanic.keyword}</button> : <strong>{mechanic.keyword}</strong>}: {mechanic.reminder}
          <div className="text-xs opacity-70">{ui('Compiled meaning: {0}', { 0: mechanic.expansion })}</div>
        </div>
      ))}
      {face?.compiledText?.some(Boolean) ? (
        <ol className="card-forge-codeblock">
          {face.compiledText.map((line, index) => <li key={index}>{line}</li>)}
        </ol>
      ) : <p className="card-forge-codeblock text-muted-foreground">{ui("No compiled spell text")}</p>}
    </section>
  );
}

function CompiledAbilitiesPanel({ face, faces, previewError, busy }) {
  const ui = useUiText();
  const [showEmptyValues, setShowEmptyValues] = useState(false);
  const [copyStatus, setCopyStatus] = useState("");
  const rawCompilation = face?.rawCompilation || "";
  const fullDefinition = (faces || []).map((entry) => entry.rawCompilation || "").filter(Boolean).join("\n\n");
  const displayedDefinition = showEmptyValues
    ? rawCompilation
    : hideEmptyDefinitionFields(rawCompilation);
  return (
    <section className="card-forge-panel card-forge-abilities-panel">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <Button type="button" variant="secondary" size="sm"
          disabled={!fullDefinition || busy || Boolean(previewError)}
          onClick={async () => {
            const copied = await copyTextToClipboard(fullDefinition);
            setCopyStatus(copied ? "Card definition copied" : "Could not copy card definition");
          }}>
          <Copy className="size-3.5" aria-hidden="true" />{ui("Copy card definition")}
        </Button>
        <span role="status" className="text-xs">{copyStatus ? ui(copyStatus) : ""}</span>
        <label className="flex cursor-pointer items-center gap-2 text-xs">
          <Checkbox
            checked={showEmptyValues}
            onCheckedChange={(checked) => setShowEmptyValues(checked === true)}
            aria-label={ui("Show empty values")}
          />
          {ui("Show empty values")}
        </label>
      </div>
      <div className="card-forge-codeblock">
        {previewError
          ? ui(previewError)
          : busy && !face
            ? ui("Preparing preview...")
            : displayedDefinition || ui("No compiled abilities")}
      </div>
    </section>
  );
}

export default function CreateCardForgeSheet({
  disabled = false,
  players = [],
  selectedPlayer = 0,
  onSelectPlayer,
  zone = "battlefield",
  onZoneChange,
  skipTriggers = false,
  onSkipTriggersChange,
  trigger = null,
}) {
  const ui = useUiText();
  const { game, state, refresh, runWasmInteraction, setStatus, semanticThreshold = 0, setSemanticThreshold, cardsMeetingThreshold = 0 } = useGame();
  const [open, setOpen] = useState(false);
  const [includeCustom, setIncludeCustom] = useState(false);
  const [expandedPreview, setExpandedPreview] = useState(false);
  const [workspaceTab, setWorkspaceTab] = useState("card");
  const [setAreaOpen, setSetAreaOpen] = useState(false);
  const [setViewRequest, setSetViewRequest] = useState({ id: 0, view: 'cards', keyword: null });
  const [setCardEditing, setSetCardEditing] = useState(false);
  const [setCardIndex, setSetCardIndex] = useState(null);
  const personalDraft = useRef(null);
  const [customSetDraft, setCustomSetDraft] = useState(emptyCommunityFormat);
  const [customFormatDraft, setCustomFormatDraft] = useState(emptyCommunityFormat);
  const [sandboxBusy, setSandboxBusy] = useState(false);
  const [catalogCard, setCatalogCard] = useState(null);
  const [seedLoading, setSeedLoading] = useState(false);
  const [saving, setSaving] = useState(false);
  const [saveMessage, setSaveMessage] = useState("");
  const [submitting, setSubmitting] = useState(false);
  const [counterShowcaseLoading, setCounterShowcaseLoading] = useState(false);
  const [previewLoading, setPreviewLoading] = useState(false);
  const [previewError, setPreviewError] = useState("");
  const [seedDraft, setSeedDraft] = useState(null);
  const [draft, setDraft] = useState(blankDraft());
  const [preview, setPreview] = useState(null);
  const [activeFace, setActiveFace] = useState("face-0");
  // The real card a draft started from, whose printing "Current printing" shows.
  const [printingName, setPrintingName] = useState(null);
  const [currentPrinting, setCurrentPrinting] = useState(null);
  const selectionRequest = useRef(0);
  const [savedTokens, setSavedTokens] = useState([]);
  const isToken = draft.token === true;
  // Resume after the browser discards and reloads this tab (see build-session.js).
  const [ownsSession, setOwnsSession] = useState(false);
  useEffect(() => {
    const session = claimBuildSession();
    if (!session) return undefined;
    setOwnsSession(true);
    if (session.draft) setDraft(session.draft);
    if (session.customSetDraft) setCustomSetDraft(session.customSetDraft);
    if (session.customFormatDraft) setCustomFormatDraft(session.customFormatDraft);
    setWorkspaceTab(session.workspaceTab);
    if (session.open) setOpen(true);
    return () => { releaseBuildSession(); setOwnsSession(false); };
  }, []);
  useEffect(() => {
    if (!ownsSession) return;
    // A card opened from a set is restored with the set; the Card tab keeps
    // the personal draft it will return to.
    const personal = setCardEditing ? personalDraft.current?.draft ?? null : draft;
    saveBuildSession({ open, workspaceTab, draft: personal, customSetDraft, customFormatDraft });
  }, [ownsSession, open, workspaceTab, draft, setCardEditing, customSetDraft, customFormatDraft]);

  const cancelSelection = useCallback(() => {
    selectionRequest.current++;
    setSeedLoading(false);
  }, []);

  const activeFaceIndex = Number(activeFace.replace("face-", "")) || 0;
  const previewFace = preview?.faces?.[activeFaceIndex] || null;
  const primaryName = preview?.faces?.[0]?.name || draft.faces[0]?.name || "Custom Card";
  const unchangedCatalogCard = catalogCard && rulesSnapshot(draft) === catalogCard.snapshot;
  const canCompile = !disabled && !submitting && !seedLoading && (unchangedCatalogCard || (Boolean(preview?.canCreate) && !previewError && !previewLoading));

  useEffect(() => {
    if (activeFaceIndex >= draft.faces.length) {
      setActiveFace("face-0");
    }
  }, [activeFaceIndex, draft.faces.length]);

  useEffect(() => {
    if (!printingName) return undefined;
    let active = true;
    (async () => {
      const imageUrl = await resolveScryfallImageUrl(printingName, "normal");
      // Custom cards have local art but no Scryfall printing; a failed
      // printing lookup must not throw their art away with it.
      const printing = imageUrl
        ? await resolveScryfallPrintingMetadata(imageUrl).catch(() => null)
        : null;
      if (active) setCurrentPrinting({ name: printingName, imageUrl, printing });
    })().catch(() => { if (active) setCurrentPrinting(null); });
    return () => { active = false; };
  }, [printingName]);
  // Renaming the card leaves that printing behind.
  const draftPrinting = currentPrinting && currentPrinting.name === draft.faces[0]?.name ? currentPrinting : null;

  // Appearance edits do not change compiler input. Keep the debounce tied to
  // the rules snapshot so printing controls never queue another WASM compile.
  const [subtypeRevision, setSubtypeRevision] = useState(0);
  useEffect(() => {
    const changed = () => setSubtypeRevision(value => value + 1);
    globalThis.addEventListener?.(CUSTOM_SUBTYPES_CHANGED, changed);
    return () => globalThis.removeEventListener?.(CUSTOM_SUBTYPES_CHANGED, changed);
  }, []);
  const previewInput = JSON.stringify(normalizeDraftForApi(draft));
  const setSubtypeDefinitions = JSON.stringify(setCardEditing ? setSubtypes(customSetDraft) : []);
  const setDefinitions = JSON.stringify(setCardEditing ? setMechanics(customSetDraft) : []);
  useEffect(() => {
    if (!open || !game) return undefined;

    let active = true;
    const timeoutId = window.setTimeout(async () => {
      setPreviewLoading(true);
      try {
        const compile = input => game.previewCustomCard(input);
        const { preview: nextPreview } = setCardEditing
          ? await prepareSetCard(JSON.parse(previewInput), JSON.parse(setDefinitions), compile, JSON.parse(setSubtypeDefinitions))
          : await previewCustomDraft(JSON.parse(previewInput), compile);
        if (!active) return;
        setPreview(nextPreview);
        setPreviewError("");
      } catch (error) {
        if (!active) return;
        setPreview(null);
        setPreviewError(String(error?.message || error));
      } finally {
        if (active) setPreviewLoading(false);
      }
    }, 180);

    return () => { active = false; window.clearTimeout(timeoutId); };
  }, [previewInput, game, open, setCardEditing, setDefinitions, setSubtypeDefinitions, subtypeRevision]);

  const loadSeed = useCallback(async ({ reroll = false } = {}) => {
    setSeedLoading(true);
    setCatalogCard(null);
    try {
      if (!game || typeof game.sampleLoadedDeckSeed !== "function") {
        throw new Error("This WASM build does not expose sampleLoadedDeckSeed");
      }
      // Samples any nonland card in the decks at the table; a reroll skips the
      // card already shown so the button always visibly changes the sample.
      const excludeName = reroll ? seedDraft?.faces?.[0]?.name || null : null;
      const seed = cloneDraft(await game.sampleLoadedDeckSeed(excludeName));
      setSeedDraft(seed);
      setDraft(seed);
      setPrintingName(seed.faces[0]?.name || null);
      setActiveFace("face-0");
      setPreviewError("");
      if (reroll) {
        setStatus(`Loaded example ${seed.faces?.[0]?.name || "a deck card"}`);
      }
    } catch {
      if (reroll && seedDraft) {
        setStatus("No other deck card is available to sample");
        return;
      }
      const fallback = blankDraft();
      setSeedDraft(fallback);
      setDraft(fallback);
      setActiveFace("face-0");
      setPreview(null);
      setPreviewError("");
      setStatus("No deck cards at the table to sample; starting from a blank card");
    } finally {
      setSeedLoading(false);
    }
  }, [game, seedDraft, setStatus]);

  useEffect(() => {
    if (!open) return undefined;
    let active = true;
    const load = () => listCustomTokens()
      .then((tokens) => { if (active) setSavedTokens(tokens); })
      .catch(() => {});
    load();
    globalThis.addEventListener?.(CUSTOM_TOKENS_CHANGED, load);
    return () => { active = false; globalThis.removeEventListener?.(CUSTOM_TOKENS_CHANGED, load); };
  }, [open]);

  // A token is a single face with no mana cost; turning it off restores a card.
  const handleTokenToggle = useCallback((checked) => {
    cancelSelection();
    setCatalogCard(null);
    setDraft((current) => {
      if (!checked) {
        const { token: _token, ...card } = current;
        return card;
      }
      return {
        ...current,
        token: true,
        layout: "single",
        hasFuse: false,
        faces: [{ ...current.faces[0], manaCost: "" }],
      };
    });
    setActiveFace("face-0");
  }, [cancelSelection]);

  const loadSavedToken = useCallback((token) => {
    cancelSelection();
    const next = cloneDraft({ layout: "single", token: true, faces: [token.face], customSubtypes: token.customSubtypes || [] });
    setDraft(next);
    setSeedDraft(next);
    setCatalogCard(null);
    setPrintingName(null);
    setActiveFace("face-0");
    setSaveMessage("");
  }, [cancelSelection]);

  const removeSavedToken = useCallback(async (token) => {
    try {
      await deleteCustomToken(token.name);
      setSaveMessage(`Deleted token ${token.name}. Cards that already create it keep their copy.`);
    } catch (error) {
      setSaveMessage(`Delete failed: ${String(error?.message || error)}`);
    }
  }, []);

  const handleOpenChange = useCallback((nextOpen) => {
    if (sandboxBusy) return;
    cancelSelection();
    setOpen(nextOpen);
    setExpandedPreview(false);
    if (nextOpen) setSaveMessage("");
  }, [cancelSelection, sandboxBusy]);

  const updateFace = useCallback((index, patch) => {
    cancelSelection();
    setDraft((current) => ({
      ...current,
      faces: current.faces.map((face, faceIndex) => (
        faceIndex === index ? { ...face, ...patch } : face
      )),
    }));
  }, [cancelSelection]);

  const toggleFaceArrayValue = useCallback((index, key, value) => {
    cancelSelection();
    setDraft((current) => ({
      ...current,
      faces: current.faces.map((face, faceIndex) => (
        faceIndex === index
          ? { ...face, [key]: toggleChoice(face[key], value) }
          : face
      )),
    }));
  }, [cancelSelection]);

  const handleLayoutChange = useCallback((nextLayout) => {
    cancelSelection();
    setDraft((current) => {
      const nextFaces = [...current.faces];
      if (nextLayout === "single") {
        return {
          ...current,
          frameLayout: undefined,
          layout: nextLayout,
          hasFuse: false,
          faces: [nextFaces[0] || blankFace()],
          presentation: current.presentation,
        };
      }
      const faceCount = nextLayout === "meld" ? 3 : 2;
      while (nextFaces.length < faceCount) {
        nextFaces.push(blankFace(faceTabLabel(nextLayout, nextFaces.length)));
      }
      if (["adventure", "omen", "prepare"].includes(nextLayout)) {
        nextFaces[1] = {
          ...nextFaces[1],
          cardTypes: [nextFaces[1].cardTypes.includes("Sorcery") ? "Sorcery" : "Instant"],
          subtypes: nextLayout === "prepare" ? [] : [nextLayout === "omen" ? "Omen" : "Adventure"],
          power: "", toughness: "", loyalty: "", defense: "",
        };
      } else if (["adventure", "omen"].includes(current.layout)) {
        nextFaces[1] = { ...nextFaces[1], subtypes: nextFaces[1].subtypes.filter(type => !["Adventure", "Omen"].includes(type)) };
      }
      if (nextLayout === "room") {
        for (let i = 0; i < 2; i++) nextFaces[i] = { ...nextFaces[i], cardTypes: ["Enchantment"], subtypes: ["Room"], power: "", toughness: "", loyalty: "", defense: "" };
      }
      if (nextLayout === "aftermath") {
        for (let i = 0; i < 2; i++) nextFaces[i] = { ...nextFaces[i], cardTypes: ["Sorcery"], subtypes: [], power: "", toughness: "", loyalty: "", defense: "" };
        if (!/^Aftermath\b/m.test(nextFaces[1].oracleText)) nextFaces[1] = { ...nextFaces[1], oracleText: `Aftermath\n${nextFaces[1].oracleText}`.trim() };
      }
      return {
        ...current,
        frameLayout: undefined,
        layout: nextLayout,
        hasFuse: nextLayout === "split" ? current.hasFuse : false,
        faces: nextFaces.slice(0, faceCount),
        presentation: current.presentation,
      };
    });
    setActiveFace("face-0");
  }, [cancelSelection]);

  const resetToSeed = useCallback(() => {
    if (!seedDraft) return;
    cancelSelection();
    setDraft(cloneDraft(seedDraft));
    setActiveFace("face-0");
  }, [seedDraft, cancelSelection]);

  const openSetCard = index => {
    cancelSelection();
    personalDraft.current = { draft, seedDraft, catalogCard, printingName };
    setSetCardIndex(index);
    setSetAreaOpen(false);
    setSetCardEditing(true);
    const next = index === null ? blankDraft() : cloneDraft(customSetDraft.customCards[index].draft);
    setDraft(next); setSeedDraft(null); setCatalogCard(null); setPrintingName(null);
    setActiveFace('face-0'); setPreview(null); setPreviewError(''); setSaveMessage('');
  };
  const closeSetCard = () => {
    cancelSelection();
    setSetAreaOpen(false);
    setSetViewRequest(current => ({ id: current.id + 1, view: 'cards', keyword: null }));
    const previous = personalDraft.current;
    if (previous) {
      setDraft(previous.draft); setSeedDraft(previous.seedDraft);
      setCatalogCard(previous.catalogCard); setPrintingName(previous.printingName);
    }
    setSetCardEditing(false); setActiveFace('face-0'); setPreview(null); setPreviewError(''); setSaveMessage('');
  };

  const openSetArea = (view, keyword = null) => {
    setSetViewRequest(current => ({ id: current.id + 1, view, keyword }));
    setSetAreaOpen(setCardEditing);
    setWorkspaceTab('sets');
  };

  const openSetMechanics = (keyword = null) => openSetArea('mechanics', keyword);

  const handleSave = useCallback(async () => {
    setSaving(true);
    setSaveMessage("");
    try {
      const savedDraft = normalizeDraftForApi(draft);
      savedDraft.faces.forEach((face, index) => {
        face.artUrl = draft.faces[index].artUrl || "";
        face.artSourceUrl = draft.faces[index].artSourceUrl || "";
        face.artCrop = draft.faces[index].artCrop || null;
      });
      // Validate this exact snapshot, even if the debounced preview is stale.
      // Printing choices are saved with the card but never sent to the engine.
      savedDraft.presentation = draft.presentation;
      if (setCardEditing) {
        const prepared = await prepareSetCard(savedDraft, setMechanics(customSetDraft), input => game.previewCustomCard(input), setSubtypes(customSetDraft));
        const card = { ...(setCardIndex === null ? {} : customSetDraft.customCards[setCardIndex]), id: setCardIndex === null ? `set:${randomUUID()}` : customSetDraft.customCards[setCardIndex].id, draft: prepared.draft };
        const cards = [...customSetDraft.customCards];
        const index = setCardIndex === null ? cards.length : setCardIndex;
        cards[index] = card;
        const next = { ...customSetDraft, customCards: cards };
        normalizeCommunityFormat(next);
        await saveCommunityItem('set', { ...(next.source ? {source:next.source} : {}), ...(next.code ? {code:next.code} : {}), name: next.name.trim(), cards, customMechanics: next.customMechanics || [], customSubtypes: setSubtypes(next) });
        setCustomSetDraft(next); setSetCardIndex(index);
        setSaveMessage(`Saved ${savedDraft.faces[0].name} to ${next.name}.`);
        return;
      }
      if (savedDraft.token) {
        const token = await saveCustomToken(savedDraft, { compile: input => game.previewCustomCard(input) });
        setCustomCardArtUrls([{ name: token.name, artUrl: draft.faces[0].artUrl }]);
        setSaveMessage(`Saved token ${token.name}. Other cards can now create it by name, for example "Create two ${token.name} tokens." Saved on this browser; saving the same name updates it.`);
        return;
      }
      await saveCustomCard(savedDraft, { compile: input => game.previewCustomCard(input) });
      setSaveMessage(`Saved ${savedDraft.faces[0].name}. Find it with Include custom cards in Build. Saved on this browser; saving the same name updates it.`);
    } catch (error) {
      setSaveMessage(`Save failed: ${String(error?.message || error)}`);
    } finally {
      setSaving(false);
    }
  }, [draft, game, setCardEditing, setCardIndex, customSetDraft]);

  const handleCompile = useCallback(async () => {
    return runWasmInteraction(async () => {
      if (!game || typeof game.createCustomCard !== "function") {
        setStatus("This WASM build does not expose custom card compilation", true);
        return;
      }
      setSubmitting(true);
      const existing = snapshotStableIds(state);
      try {
        if (unchangedCatalogCard) {
          const objectId = await game.addCardToZone(selectedPlayer, catalogCard.name, zone, skipTriggers);
          // Only this copy changes, and only when a printing choice was made.
          if (!isDefaultCardPresentation(draft.presentation)) {
            setCardPresentation(objectId, [catalogCard.name], draft.presentation, { existing });
          }
          setOpen(false);
          await refresh(`Added ${catalogCard.name}`);
          return;
        }
        const prepared = setCardEditing
          ? await prepareSetCard(normalizeDraftForApi(draft), setMechanics(customSetDraft), input => game.previewCustomCard(input), setSubtypes(customSetDraft))
          : await prepareCustomDraftForCreation(normalizeDraftForApi(draft), input => game.previewCustomCard(input));
        const objectId = await game.createCustomCard({
          draft: prepared.input,
          playerIndex: selectedPlayer,
          // A token only exists on the battlefield (CR 111.7).
          zoneName: isToken ? "battlefield" : zone,
          skipTriggers,
        });
        setCardPresentation(objectId, [draft.faces.map((face) => face.name).join(" // "), ...draft.faces.map((face) => face.name)],
          draft.presentation, { existing, builderCreated: true });
        registerCustomCardAssets([{ draft }]);
        setCustomCardArtUrls([
          ...draft.faces.map((face) => ({ name: face.name, artUrl: face.artUrl })),
          // Tokens this card creates show the art saved with them.
          ...(prepared.draft.customTokens || []).filter((token) => token.face.artUrl)
            .map((token) => ({ name: token.name, artUrl: token.face.artUrl })),
        ]);
        // The compiled card owns its text from here on, whatever printing its
        // name resolves to.
        setCompiledCardNames(draft.faces.map((face) => face.name));
        setOpen(false);
        await refresh(`Compiled ${primaryName}`);
      } catch (error) {
        setStatus(`Compile card failed: ${String(error?.message || error)}`, true);
      } finally {
        setSubmitting(false);
      }
    });
  }, [draft, game, isToken, primaryName, refresh, runWasmInteraction, selectedPlayer, setStatus, skipTriggers, zone, unchangedCatalogCard, catalogCard, state, setCardEditing, customSetDraft]);

  const handleCounterShowcase = useCallback(async () => {
    const result = await runWasmInteraction(async () => {
      if (!game || typeof game.createCustomCard !== "function") {
        setStatus("This WASM build does not expose custom card compilation", true);
        return false;
      }

      setCounterShowcaseLoading(true);
      const created = [];
      const failed = [];
      try {
        for (const preset of COUNTER_SHOWCASE_PRESET_LIST) {
          try {
            await game.createCustomCard({
              draft: normalizeDraftForApi(counterShowcaseDraft(preset)),
              playerIndex: selectedPlayer,
              counterSeed: preset.counter,
              // Reuse the placement selector so the showcase can exercise
              // counters in every visible zone without authoring one rule
              // sentence per counter kind.
              zoneName: zone,
              // This is an explicit visual lab: seed the same runtime counter
              // snapshot directly and leave normal card rules untouched.
              skipTriggers: true,
            });
            created.push(preset.label);
          } catch (error) {
            failed.push(`${preset.label}: ${String(error?.message || error)}`);
          }
        }

        if (created.length === 0) {
          setStatus("Counter showcase could not compile any card", true);
          return false;
        }

        // Counter showcase cards intentionally have descriptive custom names, so the regular
        // name-based art resolver cannot find a printing for them. Apply any
        // already-known art immediately; resolving a fallback printing must
        // never hold the WASM operation open or delay the visible cards.
        const knownArtUrl = seedDraft?.faces?.[0]?.artUrl
          || draft.faces?.[0]?.artUrl
          || "";
        setCustomCardCounterOverrides({
          [COUNTER_SHOWCASE_MIXED_PRESET.name]: COUNTER_SHOWCASE_MIXED_PRESET.overrideCounters,
          [COUNTER_SHOWCASE_THREE_THREE_PRESET.name]: COUNTER_SHOWCASE_THREE_THREE_PRESET.overrideCounters,
          [COUNTER_SHOWCASE_POSITIVE_STACK_PRESET.name]: COUNTER_SHOWCASE_POSITIVE_STACK_PRESET.overrideCounters,
        });
        setCustomCardArtUrls(COUNTER_SHOWCASE_PRESET_LIST.map((preset) => ({
          name: preset.name,
          artUrl: knownArtUrl,
        })));
        setCompiledCardNames(COUNTER_SHOWCASE_PRESET_LIST.map((preset) => preset.name));

        setOpen(false);
        await refresh(
          `Counter showcase: ${created.length} cards in ${zone}${
            failed.length > 0 ? ` (${failed.length} skipped)` : ""
          }`
        );
        if (failed.length > 0) {
          console.warn("Counter showcase skipped presets:", failed);
        }
        // Resolve a real printing after the showcase is visible. This is
        // deliberately fire-and-forget so a slow/offline art service cannot
        // make the counter loader appear stuck.
        void (async () => {
          const sampledDraft = seedDraft?.faces?.[0]?.name
            ? seedDraft
            : (typeof game.sampleLoadedDeckSeed === "function"
              ? await game.sampleLoadedDeckSeed(null).catch(() => null)
              : null);
          const artSourceName = sampledDraft?.faces?.[0]?.name || draft.faces?.[0]?.name;
          if (!artSourceName) return;
          const showcaseArtUrl = await resolveScryfallImageUrl(artSourceName, "normal").catch(() => "");
          if (!showcaseArtUrl) return;
          setCustomCardArtUrls(COUNTER_SHOWCASE_PRESET_LIST.map((preset) => ({
            name: preset.name,
            artUrl: showcaseArtUrl,
          })));
          await refresh();
        })().catch(() => {});
        return true;
      } finally {
        setCounterShowcaseLoading(false);
      }
    });
    if (result === undefined) {
      setStatus("Counter showcase is waiting for another game action to finish", true);
    }
    return result;
  }, [draft.faces, game, refresh, runWasmInteraction, seedDraft, selectedPlayer, setStatus, zone]);

  const faceTabs = useMemo(() => (
    draft.faces.map((face, index) => ({
      value: `face-${index}`,
      title: faceTabLabel(draft.layout, index),
      subtitle: index === 0 ? face.name : null,
    }))
  ), [draft.faces, draft.layout]);
  const triggerNode = trigger && isValidElement(trigger)
    ? cloneElement(trigger, {
      disabled: trigger.props.disabled || disabled,
      onClick: (event) => {
        trigger.props.onClick?.(event);
        if (!event.defaultPrevented) {
          handleOpenChange(true);
        }
      },
    })
    : null;

  const layoutControls = (
    <section className="card-forge-layout-controls">
      {!isToken && <div className="card-forge-field">
        <span>{ui("Layout")}</span>
        <LayoutPicker value={draft.layout} onChange={handleLayoutChange} />
      </div>}
      <label className="build-check">
        <Checkbox
          checked={isToken}
          onCheckedChange={(checked) => handleTokenToggle(checked === true)}
          className="h-3.5 w-3.5"
        />{ui("Token")}</label>
      {isToken ? (
        <p className="text-xs text-muted-foreground">{ui("Save a named token and other cards can create it by name, for example “Create two {0} tokens.” Tokens have no mana cost and are added to the battlefield.", { 0: draft.faces[0]?.name || "Bobble" })}</p>
      ) : null}
      {isToken && savedTokens.length ? (
        <div className="mt-2 flex flex-wrap gap-1.5" aria-label={ui("Saved tokens")}>
          {savedTokens.map((token) => (
            <span key={token.key} className="inline-flex items-center gap-0.5">
              <button
                type="button"
                className={cn("card-forge-chip", tokenKey(draft.faces[0]?.name) === token.key && "is-active")}
                onClick={() => loadSavedToken(token)}
              >{token.name}</button>
              <button
                type="button"
                className="card-forge-chip"
                aria-label={ui("Delete token {0}", { 0: token.name })}
                onClick={() => void removeSavedToken(token)}
              >×</button>
            </span>
          ))}
        </div>
      ) : null}
      {draft.layout === "prepare" ? (
        <p className="text-xs text-muted-foreground">{ui("Add a preparation ability to the main card, for example: This creature enters prepared.")}</p>
      ) : null}
      {draft.layout === "meld" ? (
        <p className="text-xs text-muted-foreground">{ui("Edit both cards and their meld result. Add a meld ability to a component’s rules text using the exact partner and result names. Adding creates both component cards in the selected zone.")}</p>
      ) : null}
      {draft.layout === "split" ? (
        <label className="build-check">
          <Checkbox
            checked={draft.hasFuse}
            onCheckedChange={(checked) => {
              setDraft((current) => ({ ...current, hasFuse: checked === true }));
            }}
            className="h-3.5 w-3.5"
          />{ui("Fuse enabled")}</label>
      ) : null}
    </section>
  );

  const editingCard = workspaceTab === "card" || (workspaceTab === "sets" && setCardEditing && !setAreaOpen);
  const editorTab = setCardEditing ? (setAreaOpen ? "set-card-editor" : "sets") : "card";

  const selectCard = async (option) => {
    const request = ++selectionRequest.current;
    setSeedLoading(true);
    setSaveMessage("");
    try {
      const next = cloneDraft(option.card?.draft || await fetchCardBuildDraft(option.name));
      if (request !== selectionRequest.current) return;
      // Custom cards have no Scryfall printing; paint their bundled art.
      if (option.card) {
        next.faces = next.faces.map((face) => ({
          ...face, artUrl: face.artUrl || customCardImageUrl(face.name, "art_crop"),
        }));
      }
      if (setCardEditing) setSetCardIndex(null);
      setDraft(next);
      setSeedDraft(next);
      setCatalogCard(option.card ? null : { name: option.name, snapshot: rulesSnapshot(next) });
      setPrintingName(option.card ? null : next.faces[0]?.name || null);
      setActiveFace("face-0");
      setPreview(null);
      setPreviewError("");
    } catch (error) {
      if (request === selectionRequest.current) setSaveMessage(`Could not load card: ${String(error?.message || error)}`);
    } finally {
      if (request === selectionRequest.current) setSeedLoading(false);
    }

  };

  const newCard = () => {
    if (setCardEditing) setSetCardIndex(null);
    cancelSelection();
    setDraft(blankDraft());
    setSeedDraft(null);
    setCatalogCard(null);
    setPrintingName(null);
    setActiveFace("face-0");
    setSaveMessage("");
  };

  const editFace = (face, index) => (
    <CardFaceEditor face={face} layoutControls={layoutControls} token={isToken}
      updateFace={patch => updateFace(index, patch)}
      toggleFaceArrayValue={(key, value) => toggleFaceArrayValue(index, key, value)} />
  );

  return (
    <>
      {triggerNode ?? (
        <button
          type="button"
          className="stone-pill inline-flex items-center rounded-none px-2.5 py-0.5 text-[13px] font-medium uppercase transition-all select-none hover:brightness-110 disabled:cursor-not-allowed disabled:opacity-45"
          disabled={disabled}
          onClick={() => handleOpenChange(true)}
        >{ui("Compile Card")}</button>
      )}

      <Sheet open={open} onOpenChange={handleOpenChange}>
        <SheetContent
          side="center"
          className="card-forge-sheet workspace-sheet overflow-hidden p-0"
          onEscapeKeyDown={event => {
            if (expandedPreview) {
              event.preventDefault();
              setExpandedPreview(false);
            } else if (event.target.closest?.(".build-card-search")?.querySelector(".build-card-search-results")) {
              event.preventDefault();
            }
          }}
          style={{
            width: "100dvw",
            maxWidth: "none",
            height: "100dvh",
            maxHeight: "100dvh",
          }}
        >
          <SheetDescription className="sr-only">{ui("Create cards and mechanics, collect cards into sets, and design custom formats for your games.")}</SheetDescription>
          <Tabs value={workspaceTab} onValueChange={tab => {
            if (saving) return;
            if (setCardEditing && tab !== "sets") closeSetCard();
            setExpandedPreview(false);
            setWorkspaceTab(tab);
          }} className="build-workspace workspace-tabs">
            <header className="build-header workspace-header">
              <SheetTitle><Layers aria-hidden="true" />{ui("Build")}</SheetTitle>
              <TabsList variant="line" aria-label={ui("Build")}>
                <TabsTrigger value="card" disabled={sandboxBusy}>{ui("Card")}</TabsTrigger>
                <TabsTrigger value="library" disabled={sandboxBusy}>{ui("Library")}</TabsTrigger>
                <TabsTrigger value="sets" disabled={sandboxBusy}>{ui("Sets")}</TabsTrigger>
                <TabsTrigger value="formats" disabled={sandboxBusy}>{ui("Formats")}</TabsTrigger>
                <TabsTrigger value="sandbox" disabled={submitting}>{ui("Sandbox")}</TabsTrigger>
              </TabsList>
              {editingCard && <div className="build-header-actions">
                <BuildCardSearch includeCustom={includeCustom} disabled={disabled || submitting} onSelect={selectCard} />
                <div className="build-split">
                  <button type="button" className="build-button" disabled={submitting} onClick={newCard}>
                    <Plus size={16} /><span>{ui("New card")}</span>
                  </button>
                  <DropdownMenu.Root>
                    <DropdownMenu.Trigger className="build-button" aria-label={ui("More card actions")}>
                      <ChevronDown size={15} />
                    </DropdownMenu.Trigger>
                    <DropdownMenu.Portal>
                      <DropdownMenu.Content className="build-menu" align="end" sideOffset={5} collisionPadding={8}>
                        <DropdownMenu.Item disabled={seedLoading || submitting} onSelect={() => void runWasmInteraction(() => loadSeed({ reroll: true }))}>
                          <RefreshCw size={15} />{ui("New sample")}
                        </DropdownMenu.Item>
                        <DropdownMenu.Item disabled={disabled || submitting || counterShowcaseLoading || seedLoading || previewLoading}
                          onSelect={() => void handleCounterShowcase()}>{ui("Load counter showcase")}</DropdownMenu.Item>
                      </DropdownMenu.Content>
                    </DropdownMenu.Portal>
                  </DropdownMenu.Root>
                </div>
                <button type="button" className="build-button build-primary"
                  disabled={disabled || saving || submitting || seedLoading || !game || draft.faces.some(face => !face.name.trim())}
                  onClick={() => void handleSave()}>{saving ? ui("Saving...") : ui(setCardEditing ? "Save to set" : "Save card")}</button>
              </div>}
            </header>
            {(!setCardEditing || setAreaOpen) && <TabsContent forceMount value="sets" className="min-h-0 flex-1 overflow-y-auto data-[state=inactive]:hidden">
              <CommunityFormatEditor key={setViewRequest.id} initialView={setViewRequest.view} initialMechanic={setViewRequest.keyword} onBackToCard={setAreaOpen ? () => setSetAreaOpen(false) : undefined} kind="set" active={open && workspaceTab === 'sets'} value={customSetDraft} onChange={setCustomSetDraft} onEditCard={setAreaOpen ? undefined : openSetCard} />
            </TabsContent>}
            <TabsContent forceMount value="formats" className="min-h-0 flex-1 overflow-y-auto data-[state=inactive]:hidden">
              <CommunityFormatEditor active={open && workspaceTab === 'formats'} value={customFormatDraft} onChange={setCustomFormatDraft} />
            </TabsContent>
            <TabsContent value="library" className="min-h-0 flex-1 overflow-y-auto"><BuildLibrary currentSet={customSetDraft} /></TabsContent>
            <TabsContent forceMount value="sandbox" className="min-h-0 flex-1 overflow-y-auto data-[state=inactive]:hidden">
              <SandboxPanel currentDraft={draft} onBusyChange={setSandboxBusy} onStarted={() => setOpen(false)} />
            </TabsContent>
            <TabsContent value={editorTab} className="build-editor">
              {setCardEditing && <div className="build-context">
                <strong>{ui("Set workspace")} / {customSetDraft.name}</strong>
                <button type="button" className="build-button" disabled={saving} onClick={() => openSetArea("mechanics")}>{ui("Set mechanics")}</button>
                <button type="button" className="build-button" disabled={saving} onClick={() => openSetArea("subtypes")}>{ui("Set subtypes")}</button>
                <button type="button" className="build-button" disabled={saving} onClick={closeSetCard}>{ui("Back to set")}</button>
              </div>}
              {(seedLoading || counterShowcaseLoading || saveMessage) && <p role="status" className="build-notice">
                {seedLoading ? ui("Loading deck sample...") : counterShowcaseLoading ? ui("Loading counters...") : ui(saveMessage)}
              </p>}
              <div className="card-forge-grid" data-expanded={expandedPreview}>
                <CardPrintingStage
                  draft={draft}
                  faceIndex={activeFaceIndex}
                  printing={draftPrinting}
                  expanded={expandedPreview}
                  onExpand={() => setExpandedPreview(current => !current)}
                  onPresentationChange={presentation => setDraft(current => ({ ...current, presentation }))}
                />
                <div className="card-forge-details">
                  <div className="build-heading">
                    <h2>{ui("Card details")}</h2>
                    <button type="button" className="build-quiet" disabled={!seedDraft} onClick={resetToSeed} title={ui("Reset changes")}>
                      <Undo2 size={16} />{ui("Reset")}
                    </button>
                  </div>
                  {draft.faces.length === 1 ? editFace(draft.faces[0], 0) : (
                    <Tabs value={activeFace} onValueChange={setActiveFace} className="card-forge-face-tabs">
                      <TabsList variant="line">
                        {faceTabs.map(tab => (
                          <TabsTrigger key={tab.value} value={tab.value}>
                            {ui(tab.title)}
                            {tab.subtitle && <span className="card-forge-tab-subtitle">{ui(tab.subtitle)}</span>}
                          </TabsTrigger>
                        ))}
                      </TabsList>
                      {draft.faces.map((face, index) => (
                        <TabsContent key={index} value={`face-${index}`}>{editFace(face, index)}</TabsContent>
                      ))}
                    </Tabs>
                  )}
                </div>
                <div className="card-forge-side">
                  <label className="card-forge-oracle-panel">
                    <span className="build-heading">{ui("Oracle text")}</span>
                    <textarea className="card-forge-inline-rules" aria-label={ui("Rules text")}
                      placeholder={ui("Write oracle-style rules text here...")}
                      value={draft.faces[activeFaceIndex]?.oracleText ?? ""}
                      onChange={event => updateFace(activeFaceIndex, { oracleText: event.target.value })} />
                  </label>
                  <section className="card-forge-compilation build-rule" aria-label={ui("Compilation")}>
                    <div className="build-heading">
                      <h2>{ui("Compilation")}</h2>
                      {previewLoading ? <span className="build-status">{ui("Preparing preview...")}</span>
                        : previewFace && !previewError && <span className="build-status"><CircleCheck size={16} />{ui("Ready")}</span>}
                    </div>
                    <Tabs defaultValue="text">
                      <TabsList variant="line">
                        <TabsTrigger value="text">{ui("Compiled text")}</TabsTrigger>
                        <TabsTrigger value="abilities">{ui("Abilities")}</TabsTrigger>
                      </TabsList>
                      <TabsContent value="text">
                        <CompilePanel face={previewFace} previewError={previewError} busy={previewLoading} onOpenMechanic={setCardEditing ? openSetMechanics : undefined} />
                      </TabsContent>
                      <TabsContent value="abilities">
                        <CompiledAbilitiesPanel face={previewFace} faces={preview?.faces} previewError={previewError} busy={previewLoading} />
                      </TabsContent>
                    </Tabs>
                    <details className="build-disclosure">
                      <summary><SlidersHorizontal size={16} />{ui("Compilation settings")}</summary>
                      {[
                        ["enforceFilterClaims", "Enforce filter coverage"],
                        ["enforceLineClaims", "Enforce whole-line coverage"],
                      ].map(([key, label]) => (
                        <label key={key} className="build-check">
                          <Checkbox checked={draft[key] !== false}
                            onCheckedChange={checked => setDraft(current => ({ ...current, [key]: checked === true }))} />
                          {ui(label)}
                        </label>
                      ))}
                    </details>
                  </section>
                </div>
              </div>
              <footer className="build-footer">
                <div className="build-filters">
                  <label className="build-check">
                    <input type="checkbox" checked={includeCustom} onChange={event => setIncludeCustom(event.target.checked)} />
                    {ui("Include custom cards")}
                  </label>
                  <div className="build-fidelity">
                    <span>{ui("Fidelity")}</span>
                    <Slider aria-label={ui("Card fidelity threshold")} min={0} max={100} step={1}
                      value={[Math.round(semanticThreshold)]} onValueChange={([value]) => setSemanticThreshold(value)} />
                    <span className="tabular-nums">{Math.round(semanticThreshold)}%</span>
                    <Popover>
                      <PopoverTrigger asChild>
                        <button type="button" className="build-quiet" aria-label={ui("What does fidelity do?")}><CircleHelp size={16} /></button>
                      </PopoverTrigger>
                      <PopoverContent side="top" data-ui-layer="tooltip" className="workspace-help">
                        {ui("Fidelity compares compiled text with printed Oracle text. Lower the threshold to find more cards. At 0% all cards are shown. {0} cards meet the current threshold. This setting is shared with Settings.", { 0: cardsMeetingThreshold })}
                      </PopoverContent>
                    </Popover>
                  </div>
                </div>
                <div className="build-card-toolbar-actions">
                  <label>{ui("Player")}
                    <select value={selectedPlayer} onChange={event => onSelectPlayer?.(Number(event.target.value))}>
                      {players.map(player => <option key={player.id} value={player.id}>{player.name}</option>)}
                    </select>
                  </label>
                  <label>{ui("Zone")}
                    <select value={isToken ? "battlefield" : zone} disabled={isToken} onChange={event => onZoneChange?.(event.target.value)}>
                      {ZONE_OPTIONS.map(([value, label]) => <option key={value} value={value}>{ui(label)}</option>)}
                    </select>
                  </label>
                  <label className="build-check">
                    <Checkbox checked={skipTriggers} onCheckedChange={checked => onSkipTriggersChange?.(checked === true)} />
                    {ui("Skip triggers")}
                  </label>
                  <button type="button" className="build-button card-forge-submit" disabled={!canCompile} onClick={() => void handleCompile()}>
                    <Plus size={16} />{submitting ? ui("Adding...") : ui("Add to game")}
                  </button>
                </div>
              </footer>
            </TabsContent>
          </Tabs>
        </SheetContent>
      </Sheet>
    </>
  );
}
