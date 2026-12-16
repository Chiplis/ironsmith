import { useState } from "react";
import { Check, ChevronDown, Minus, Plus } from "lucide-react";
import { DropdownMenu } from "radix-ui";
import useUiText from "@/i18n/useUiText";
import { manaSymbolUrl } from "@/lib/mana-assets";
import CustomCardArtEditor from "./CustomCardArtEditor";

const SUPER_TYPES = ["Legendary", "Basic", "Snow", "World"];
const CARD_TYPES = ["Artifact", "Battle", "Creature", "Enchantment", "Instant", "Kindred", "Land", "Planeswalker", "Sorcery"];
const COLOR_CODES = ["W", "U", "B", "R", "G"];

function TypePicker({ label, options, values, onToggle }) {
  const ui = useUiText();
  const selection = values.map(value => ui(value)).join(" · ") || ui("None");
  return (
    <div className="card-forge-field">
      <span>{label}</span>
      <DropdownMenu.Root>
        <DropdownMenu.Trigger className="build-picker" aria-label={label} title={selection}>
          <span>{selection}</span><ChevronDown size={16} />
        </DropdownMenu.Trigger>
        <DropdownMenu.Portal>
          <DropdownMenu.Content className="build-menu" align="start" sideOffset={4} collisionPadding={8} aria-label={label}>
            {options.map(option => (
              <DropdownMenu.CheckboxItem key={option} checked={values.includes(option)}
                onCheckedChange={() => onToggle(option)} onSelect={event => event.preventDefault()}>
                {ui(option)}
                <DropdownMenu.ItemIndicator><Check size={15} /></DropdownMenu.ItemIndicator>
              </DropdownMenu.CheckboxItem>
            ))}
          </DropdownMenu.Content>
        </DropdownMenu.Portal>
      </DropdownMenu.Root>
    </div>
  );
}

function ManaCost({ value, onChange }) {
  const ui = useUiText();
  const symbols = value.match(/\{[^{}]+\}/g) ?? [];
  const icons = symbols.map(symbol => manaSymbolUrl(symbol.slice(1, -1)));
  const showIcons = symbols.length > 0 && symbols.length <= 5 && symbols.join("") === value && icons.every(Boolean);
  return (
    <label className="card-forge-field">
      {ui("Mana cost")}
      <span className="build-cost">
        <input className="card-forge-inline-cost" placeholder="{2}{W}{U}" value={value}
          onChange={event => onChange(event.target.value)} />
        {showIcons && <span aria-hidden="true">{icons.map((url, i) => <img key={i} alt="" src={url} />)}</span>}
      </span>
    </label>
  );
}

function Stat({ label, value, onChange, numeric = false, placeholder }) {
  const ui = useUiText();
  const canStep = value === "" || /^-?\d+$/.test(value);
  return (
    <div className="card-forge-field">
      <span>{label}</span>
      <div className="build-stepper">
        <button type="button" aria-label={ui("Decrease {0}", { 0: label })} disabled={!canStep || (numeric && Number(value) <= 0)}
          onClick={() => onChange(String(Number(value) - 1))}><Minus size={16} /></button>
        <input aria-label={label} type={numeric ? "number" : "text"} min={numeric ? 0 : undefined}
          placeholder={placeholder} value={value} onChange={event => onChange(event.target.value)} />
        <button type="button" aria-label={ui("Increase {0}", { 0: label })} disabled={!canStep}
          onClick={() => onChange(String(Number(value) + 1))}><Plus size={16} /></button>
      </div>
    </div>
  );
}

export default function CardFaceEditor({ face, token, updateFace, toggleFaceArrayValue, layoutControls }) {
  const ui = useUiText();
  // Retain a trailing comma or space while typing a multi-subtype value.
  const [subtypes, setSubtypes] = useState(null);
  const [allStats, setAllStats] = useState(false);
  const showPowerToughness = allStats || face.cardTypes.includes("Creature")
    || face.subtypes.some(subtype => /^vehicle$/i.test(subtype)) || face.power !== "" || face.toughness !== "";
  return (
    <div className="build-form">
      <div className="build-pair build-name-row">
        <label className="card-forge-field">
          {ui("Card name")}
          <input className="card-forge-inline-name" value={face.name}
            onChange={event => updateFace({ name: event.target.value })} />
        </label>
        {!token && <ManaCost value={face.manaCost} onChange={manaCost => updateFace({ manaCost })} />}
      </div>
      {layoutControls}
      <CustomCardArtEditor key={face.name} face={face} updateFace={updateFace} />
      <div className="build-rule flex items-center justify-between gap-2">
        <h3>{ui("Type line")}</h3>
        <label className="build-check">
          <input type="checkbox" checked={allStats} onChange={event => setAllStats(event.target.checked)} />
          {ui("Show all stats")}
        </label>
      </div>
      <div className="build-pair">
        <TypePicker label={ui("Supertypes")} values={face.supertypes} options={SUPER_TYPES}
          onToggle={value => toggleFaceArrayValue("supertypes", value)} />
        <TypePicker label={ui("Card types")} values={face.cardTypes} options={CARD_TYPES}
          onToggle={value => toggleFaceArrayValue("cardTypes", value)} />
      </div>
      <label className="card-forge-field">
        {ui("Subtypes")}
        <input placeholder={ui("Wizard, Human")} value={subtypes ?? face.subtypes.join(", ")}
          onBlur={() => setSubtypes(null)}
          onChange={event => {
            setSubtypes(event.target.value);
            updateFace({ subtypes: event.target.value.split(",").map(part => part.trim()).filter(Boolean) });
          }} />
      </label>
      <div className="card-forge-field">
        <span>{ui("Color indicator")}</span>
        <div className="build-colors">
          {COLOR_CODES.map(color => (
            <button type="button" key={color} aria-label={color} aria-pressed={face.colorIndicator.includes(color)}
              onClick={() => toggleFaceArrayValue("colorIndicator", color)}>
              <img src={manaSymbolUrl(color)} alt="" />
            </button>
          ))}
        </div>
      </div>
      <div className="build-pair">
        {showPowerToughness && <>
          <Stat label={ui("Power")} value={face.power} placeholder={ui("2 or *")} onChange={power => updateFace({ power })} />
          <Stat label={ui("Toughness")} value={face.toughness} placeholder={ui("2 or *+1")} onChange={toughness => updateFace({ toughness })} />
        </>}
        {(allStats || face.cardTypes.includes("Planeswalker") || face.loyalty !== "") &&
          <Stat numeric label={ui("Loyalty")} value={face.loyalty} onChange={loyalty => updateFace({ loyalty })} />}
        {(allStats || face.cardTypes.includes("Battle") || face.defense !== "") &&
          <Stat numeric label={ui("Defense")} value={face.defense} onChange={defense => updateFace({ defense })} />}
      </div>
    </div>
  );
}
