import { searchBundledCustomCards } from "@/lib/bundled-custom-sets";
import { Search } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { useGame } from "@/context/GameContext";
import useUiText from "@/i18n/useUiText";
import { CUSTOM_CARD_LIBRARY_CHANGED, listSavedCustomCards, customCardOptions } from "@/lib/custom-card-library";

export default function BuildCardSearch({ onSelect, disabled, includeCustom: controlledCustom, defaultIncludeCustom = false }) {
  const { game, semanticThreshold } = useGame();
  const ui = useUiText();
  const [query, setQuery] = useState("");
  const [localCustom, setLocalCustom] = useState(defaultIncludeCustom);
  const includeCustom = controlledCustom ?? localCustom;
  const input = useRef(null);
  const [expanded, setExpanded] = useState(false);
  const [cards, setCards] = useState([]);
  const [options, setOptions] = useState([]);
  const [error, setError] = useState("");
  useEffect(() => {
    if (!includeCustom) return undefined;
    let active = true;
    const load = async () => {
      const results = await Promise.allSettled([listSavedCustomCards()]);
      if (!active) return;
      setCards(results.flatMap(result => result.status === "fulfilled" ? result.value : []));
      setError(results.filter(result => result.status === "rejected").map(result => String(result.reason?.message || result.reason)).join(". "));
    };
    void load();
    window.addEventListener(CUSTOM_CARD_LIBRARY_CHANGED, load);
    return () => { active = false; window.removeEventListener(CUSTOM_CARD_LIBRARY_CHANGED, load); };
  }, [includeCustom]);
  useEffect(() => {
    let active = true;
    const timer = setTimeout(async () => {
      try {
        const names = query.trim() ? await game?.autocompleteCardNames(query.trim(), 8) || [] : [];
        const bundled=includeCustom ? await searchBundledCustomCards(query) : [];
        if (active) setOptions([
          ...bundled,
          ...(includeCustom && query.trim() ? customCardOptions(cards, query) : []),
          ...names.map(name => ({ name })),
        ]);
      } catch (error) { if (active) setError(String(error?.message || error)); }
    }, 150);
    return () => { active = false; clearTimeout(timer); };
  }, [query, game, includeCustom, cards, semanticThreshold]);
  const choose = option => {
    onSelect(option);
    setQuery("");
    setOptions([]);
    setExpanded(false);
    input.current?.focus();
  };
  const inHeader = controlledCustom != null;
  return <section className="build-card-search"
    onBlur={event => { if (!event.currentTarget.contains(event.relatedTarget)) setExpanded(false); }}
    onKeyDown={event => {
      if (!expanded || !options.length) return;
      if (event.key === "Escape") {
        event.preventDefault();
        input.current?.focus();
        setExpanded(false);
      } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        event.preventDefault();
        const items = [input.current, ...event.currentTarget.querySelectorAll(".build-card-search-results button")];
        const index = items.indexOf(event.target);
        items[(index + (event.key === "ArrowDown" ? 1 : -1) + items.length) % items.length].focus();
      }
    }}>
    <div className="build-search-box">
      <Search size={17} aria-hidden="true" />
      <input ref={input} type="search" aria-label={ui("Search cards")} value={query} disabled={disabled}
        placeholder={ui(inHeader ? "Search cards" : "Find a card to add or edit")}
        onFocus={() => setExpanded(true)}
        onKeyDown={event => {
          if (event.key === "Enter" && expanded && options.length) {
            event.preventDefault();
            choose(options[0]);
          }
        }}
        onChange={event => { setQuery(event.target.value); setOptions([]); setExpanded(true); }} />
    </div>
    {!inHeader && <label className="build-check"><input type="checkbox" checked={includeCustom} onChange={event => setLocalCustom(event.target.checked)} />{ui("Include custom cards")}</label>}
    {error && <p role="status">{error}</p>}
    {expanded && options.length > 0 && <div className="build-card-search-results" aria-label={ui("Matching cards")}>
      {options.map((option, index) => <button type="button" key={option.card?.id || `${option.name}-${index}`} disabled={disabled}
        onMouseDown={event => event.preventDefault()}
        onClick={() => choose(option)}>
        {option.name}{option.card ? ` · ${ui("Custom")}` : ""}
      </button>)}
    </div>}
  </section>;
}
