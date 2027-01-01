import { useMemo, useState } from "react";
import { Check, ImagePlus, Minus, PenLine, Plus } from "lucide-react";
import useUiText from "@/i18n/useUiText";
import { cardEditRegions, creditsRect, editingRect, rulesEditingRect, splitTitle, typeRect } from "@/lib/card-glint/edit-regions.mjs";
import { draftTypeLine } from "@/lib/card-glint/draft.mjs";
import { currentCardImageUrl } from "@/lib/card-image-variants";
import { manaSymbolUrl } from "@/lib/mana-assets";
import { cn } from "@/lib/utils";
import BuildPopover from "./BuildPopover";
import CustomCardArtEditor from "./CustomCardArtEditor";

const SUPER_TYPES = ["Legendary", "Basic", "Snow", "World"];
const CARD_TYPES = ["Artifact", "Battle", "Creature", "Enchantment", "Instant", "Kindred", "Land", "Planeswalker", "Sorcery"];
const COLOR_CODES = ["W", "U", "B", "R", "G"];

const step = (value, by) => String(Number(value) + by);
const isNumeric = value => value === "" || /^-?\d+$/.test(value);

function placement(rect, editing = rect) {
  const style = {};
  ["x", "y", "w", "h"].forEach((axis, index) => {
    style[`--${axis}`] = `${rect[index] * 100}%`;
    style[`--edit-${axis}`] = `${editing[index] * 100}%`;
  });
  return style;
}

// The stats that apply to a face, and the ones its painted stat box shows.
function faceStats(face, showAll) {
  const has = type => face.cardTypes.includes(type);
  const vehicle = face.subtypes.some(subtype => /^vehicle$/i.test(subtype));
  const groups = [];
  if (showAll || has("Creature") || vehicle || face.power !== "" || face.toughness !== "") groups.push(["power", "toughness"]);
  if (showAll || has("Planeswalker") || face.loyalty !== "") groups.push(["loyalty"]);
  if (showAll || has("Battle") || face.defense !== "") groups.push(["defense"]);
  // A lone power or toughness is not printed, so it stays visible in its field.
  const isPainted = group => group.every(key => face[key] !== "");
  const boxed = groups.find(isPainted) ?? groups[0];
  return { groups, boxed, painted: Boolean(boxed) && isPainted(boxed) };
}

function Chips({ label, options, values, onToggle }) {
  const ui = useUiText();
  return (
    <div className="card-forge-field" role="group" aria-label={label}>
      <span>{label}</span>
      <div className="build-chips">
        {options.map(option => {
          const active = values.includes(option);
          return (
            <button key={option} type="button" role="checkbox" aria-checked={active}
              className={cn("card-forge-chip", active && "is-active")} onClick={() => onToggle(option)}>
              {active && <Check size={13} aria-hidden="true" />}{ui(option)}
            </button>
          );
        })}
      </div>
    </div>
  );
}

function Stat({ label, value, onChange, numeric = false, placeholder }) {
  const ui = useUiText();
  const canStep = isNumeric(value);
  return (
    <div className="card-forge-field">
      <span>{label}</span>
      <div className="build-stepper">
        <button type="button" aria-label={ui("Decrease {0}", { 0: label })} disabled={!canStep || (numeric && Number(value) <= 0)}
          onClick={() => onChange(step(value, -1))}><Minus size={16} /></button>
        <input aria-label={label} type={numeric ? "number" : "text"} min={numeric ? 0 : undefined}
          placeholder={placeholder} value={value} onChange={event => onChange(event.target.value)} />
        <button type="button" aria-label={ui("Increase {0}", { 0: label })} disabled={!canStep}
          onClick={() => onChange(step(value, 1))}><Plus size={16} /></button>
      </div>
    </div>
  );
}

function useStatFields() {
  const ui = useUiText();
  return {
    power: { label: ui("Power"), placeholder: ui("2 or *") },
    toughness: { label: ui("Toughness"), placeholder: ui("2 or *+1") },
    loyalty: { label: ui("Loyalty"), numeric: true },
    defense: { label: ui("Defense"), numeric: true },
  };
}

function TypeEditor({ face, updateFace, toggle, stats, showAll, onShowAll }) {
  const ui = useUiText();
  const fields = useStatFields();
  // Retain a trailing comma or space while typing a multi-subtype value.
  const [subtypes, setSubtypes] = useState(null);
  return (
    <div className="build-form">
      <Chips label={ui("Supertypes")} options={SUPER_TYPES} values={face.supertypes} onToggle={value => toggle("supertypes", value)} />
      <Chips label={ui("Card types")} options={CARD_TYPES} values={face.cardTypes} onToggle={value => toggle("cardTypes", value)} />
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
              onClick={() => toggle("colorIndicator", color)}>
              <img src={manaSymbolUrl(color)} alt="" />
            </button>
          ))}
        </div>
      </div>
      {stats.length > 0 && <div className="build-pair">
        {stats.map(key => <Stat key={key} {...fields[key]} value={face[key]} onChange={value => updateFace({ [key]: value })} />)}
      </div>}
      <label className="build-check">
        <input type="checkbox" checked={showAll} onChange={event => onShowAll(event.target.checked)} />
        {ui("Show all stats")}
      </label>
    </div>
  );
}

function StatBox({ rect, face, group, painted, updateFace, name }) {
  const fields = useStatFields();
  return (
    <div className="card-edit__stats" data-painted={painted} style={placement(rect, editingRect(rect, group.length > 1 ? .24 : .15, .07))}>
      {group.map((key, index) => (
        <span key={key}>
          {index > 0 && <i aria-hidden="true">/</i>}
          <input aria-label={name(fields[key].label)} title={fields[key].label} placeholder="–" spellCheck={false}
            inputMode={fields[key].numeric ? "numeric" : undefined} value={face[key]}
            onChange={event => {
              const { value } = event.target;
              if (!fields[key].numeric || /^\d*$/.test(value)) updateFace({ [key]: value });
            }}
            onFocus={event => event.target.select()}
            onKeyDown={event => {
              const by = { ArrowUp: 1, ArrowDown: -1 }[event.key];
              if (event.key === "Enter") event.currentTarget.blur();
              if (!by || !isNumeric(face[key]) || (fields[key].numeric && Number(face[key]) + by < 0)) return;
              event.preventDefault();
              updateFace({ [key]: step(face[key], by) });
            }} />
        </span>
      ))}
    </div>
  );
}

function FaceFields({ region, face, token, hasArt, name, updateFace, toggle, onFocus }) {
  const ui = useUiText();
  const [showAll, setShowAll] = useState(false);
  const symbols = face.manaCost.match(/\{[^{}]+\}/g)?.length ?? 0;
  const { rotation } = region;
  const title = token ? { name: region.title } : splitTitle(region.title, rotation, symbols);
  const { groups, boxed, painted } = faceStats(face, showAll);
  const box = region.stats && boxed;
  const upright = Math.abs(rotation) === 90 || undefined;
  const typeLine = draftTypeLine(face);
  const finish = event => { if (event.key === "Enter") event.currentTarget.blur(); };
  return (
    <div className="card-edit__face" onFocusCapture={onFocus}>
      <input className="card-edit__field card-edit__name card-forge-inline-name" aria-label={name(ui("Card name"))}
        placeholder={ui("Card name")} spellCheck={false} data-upright={upright} value={face.name}
        style={placement(title.name, editingRect(title.name, .5, .054))}
        onKeyDown={finish} onChange={event => updateFace({ name: event.target.value })} />
      {title.cost && <input className="card-edit__field card-edit__cost card-forge-inline-cost" aria-label={name(ui("Mana cost"))}
        placeholder={ui("Mana cost")} spellCheck={false} data-upright={upright} value={face.manaCost}
        style={placement(title.cost, editingRect(title.cost, .38, .054))}
        onKeyDown={finish} onChange={event => updateFace({ manaCost: event.target.value })} />}
      {region.art && <BuildPopover label={ui("Artwork")} trigger={
        <button type="button" className="card-edit__area card-edit__art" aria-label={name(ui("Artwork"))} data-empty={!hasArt || undefined} 
          style={{ ...placement(region.art), "--art": face.artUrl ? `url(${JSON.stringify(currentCardImageUrl(face.artUrl))})` : undefined }}>
          <span><ImagePlus size={15} aria-hidden="true" />{ui("Artwork")}</span>
        </button>
      }>
        <CustomCardArtEditor key={face.name} face={face} updateFace={updateFace} />
      </BuildPopover>}
      <BuildPopover label={ui("Type line")} trigger={
        <button type="button" className="card-edit__area card-edit__type" aria-label={name(ui("Type line"))} title={typeLine}
          data-empty={!typeLine || undefined} data-upright={upright} style={placement(typeRect(region.type, rotation))}>
          <span>{typeLine || ui("Type line")}</span>
        </button>
      }>
        <TypeEditor face={face} updateFace={updateFace} toggle={toggle} showAll={showAll} onShowAll={setShowAll}
          stats={groups.filter(group => group !== box).flat()} />
      </BuildPopover>
      <textarea className="card-edit__field card-edit__rules card-forge-inline-rules" aria-label={name(ui("Rules text"))}
        placeholder={ui("Write oracle-style rules text here...")} value={face.oracleText}
        style={placement(region.rules, rulesEditingRect(region.rules, region.stats))}
        onChange={event => updateFace({ oracleText: event.target.value })} />
      {box && <StatBox rect={region.stats} face={face} group={box} painted={painted} updateFace={updateFace} name={name} />}
    </div>
  );
}

// Real form controls laid over the painted card. At rest they are transparent, so
// the card's own ink shows; the focused one turns opaque and edits in place.
export default function CardInlineEditor({ draft, faceIndex, api, face, painted, faceLabel, updateFace, toggleFaceArrayValue, onFaceFocus, onFooterClick }) {
  const ui = useUiText();
  const regions = useMemo(() => cardEditRegions(painted ? api : null, face, faceIndex), [api, face, faceIndex, painted]);
  const credits = regions[0].footer && creditsRect(regions[0].footer);
  // The painter leaves empty credits blank, so name the ones still to fill in.
  const missing = [!face?.artist && ui("Artist"), !(face?.collectorSetCode || face?.setCode) && ui("Set")].filter(Boolean);
  const shown = regions.filter(region => draft.faces[region.index]);
  return (
    <div className="card-edit" data-painted={painted}>
      {shown.map(region => (
        <FaceFields key={region.index} region={region} face={draft.faces[region.index]} token={draft.token === true}
          hasArt={Boolean((face?.faces?.[region.index] ?? face)?.illustration)}
          // Both panels of a shared card are on screen, so their fields need distinct names.
          name={label => shown.length > 1 ? `${faceLabel(region.index)}: ${label}` : label}
          updateFace={patch => updateFace(region.index, patch)}
          toggle={(key, value) => toggleFaceArrayValue(region.index, key, value)}
          onFocus={() => onFaceFocus(region.index)} />
      ))}
      {credits && <button type="button" className="card-edit__area card-edit__credits" data-upright={credits[3] > credits[2] || undefined}
        data-partial={missing.length === 1 || undefined} aria-label={ui("Edit printed credits")} title={ui("Printing & credits")}
        style={placement(credits)} onClick={onFooterClick}>
        {missing.length > 0 && <span><PenLine size={11} aria-hidden="true" />{missing.join(" · ")}</span>}
      </button>}
    </div>
  );
}
