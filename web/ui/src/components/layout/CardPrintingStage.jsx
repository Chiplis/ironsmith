import { useEffect, useMemo, useState } from "react";
import { Maximize2, Minimize2, Palette } from "lucide-react";
import CardGlintLivePreview from "@/components/cards/CardGlintLivePreview";
import BuildPopover from "./BuildPopover";
import CardInlineEditor from "./CardInlineEditor";
import { Checkbox } from "@/components/ui/checkbox";
import useUiText from "@/i18n/useUiText";
import { cardGlintDraftFace } from "@/lib/card-glint/draft.mjs";
import {
  CARD_BORDER_COLORS,
  CARD_CREDIT_LIMITS,
  CARD_GLINT_FINISHES,
  CARD_RARITIES,
} from "@/lib/card-glint/printing-choices.mjs";
import { loadCardGlint } from "@/lib/card-glint/session.mjs";
import { cn } from "@/lib/utils";

function cyclePresentation(options, value) {
  const index = options.findIndex((option) => option.id === value);
  return options[(index + 1) % options.length].id;
}

function PresentationChoices({ label, options, value, onChange, translate = true }) {
  const ui = useUiText();
  return (
    <label className="card-forge-inline-row">
      <span className="card-forge-section-label">{label}</span>
      <select
        className="card-forge-input card-forge-input--compact"
        value={value ?? ""}
        onChange={(event) => onChange(options.find((option) => String(option.id ?? "") === event.target.value)?.id ?? null)}
      >
        {options.map((option) => (
          <option key={String(option.id)} value={option.id ?? ""} disabled={option.disabled} title={option.reason}>
            {translate ? ui(option.label) : option.label}
          </option>
        ))}
      </select>
    </label>
  );
}

// Footer credits. The frame places them where its real printings do; an empty
// field keeps the printing's own credit, shown as the placeholder.
function CreditFields({ presentation, printing, onChange }) {
  const ui = useUiText();
  const printed = printing?.printing ?? {};
  const fields = [
    { key: "artist", label: ui("Artist"), placeholder: printed.artist || ui("Artist name"), wide: true },
    { key: "setCode", label: ui("Set"), placeholder: printed.set?.toUpperCase() || "SET" },
    { key: "collectorNumber", label: ui("Number"), placeholder: printed.collector_number || "001" },
  ];
  return (
    <div className="card-forge-credit-fields">
      {fields.map(({ key, label, placeholder, wide }) => (
        <label key={key} className={cn("card-forge-inline-subtypes", wide && "card-forge-credit-field--wide")}>
          <span className="card-forge-section-label">{label}</span>
          <input
            className="card-forge-input card-forge-input--compact"
            maxLength={CARD_CREDIT_LIMITS[key]}
            placeholder={placeholder}
            spellCheck={false}
            value={presentation[key] ?? ""}
            onChange={(event) => onChange({ [key]: key === "setCode" ? event.target.value.toUpperCase() : event.target.value })}
          />
        </label>
      ))}
    </div>
  );
}

// card-glint's style catalog, with each style's support for this card.
function usePrintingStyles(face) {
  const faceKey = face ? JSON.stringify(face) : null;
  const [api, setApi] = useState(null);
  useEffect(() => {
    let cancelled = false;
    loadCardGlint().then((value) => { if (!cancelled) setApi(value); }).catch(() => {});
    return () => { cancelled = true; };
  }, []);
  return useMemo(() => {
    if (!api?.printingStyles || !faceKey) return [];
    const { printingChoice: _choice, ...source } = JSON.parse(faceKey);
    return api.printingStyles.map((style) => {
      const frames = api.printingStyleOptions(source, style);
      const supported = frames.find((frame) => frame.supported);
      return { style, frames, disabled: !supported, reason: supported ? undefined : frames[0]?.reason };
    });
  }, [api, faceKey]);
}

// The card being built. With `editing`, its text, art and stats are edited in
// place; clicking its border or set symbol cycles the border color or rarity.
export default function CardPrintingStage({ draft, faceIndex, printing, onPresentationChange, expanded, onExpand, editing, actions, children }) {
  const ui = useUiText();
  const [previewEffects, setPreviewEffects] = useState(false);
  const [printingOpen, setPrintingOpen] = useState(false);
  const presentation = draft.presentation;
  const face = useMemo(() => cardGlintDraftFace(draft, faceIndex, printing), [draft, faceIndex, printing]);
  // Style support depends on the card, not on the chosen style.
  const sourceFace = useMemo(() => cardGlintDraftFace({ ...draft, presentation: { ...presentation, style: "match", frame: null, borderColor: null } },
    faceIndex, printing), [draft, faceIndex, printing, presentation]);
  const styles = usePrintingStyles(sourceFace);
  const selected = styles.find((entry) => entry.style.id === presentation.style);
  const change = (patch) => onPresentationChange({ ...presentation, ...patch });
  const printingControls = (
    <BuildPopover label={ui("Printing & credits")} open={printingOpen} onOpenChange={setPrintingOpen} side="bottom" align="end"
      trigger={<button type="button" className="build-quiet"><Palette size={16} />{ui("Printing & credits")}</button>}>
      <div className="build-print-settings">
        <label className="build-check build-finish"
          title={ui("Preview foil and print textures (uses more graphics resources)")}>
          <Checkbox checked={previewEffects} onCheckedChange={(checked) => setPreviewEffects(checked === true)}
            className="h-3.5 w-3.5" />{ui("Preview finish effects")}
        </label>
        {previewEffects ? (
          <div className="build-pair">
            <PresentationChoices label={ui("Finish")} options={CARD_GLINT_FINISHES} value={presentation.finish}
              onChange={(finish) => change({ finish })} />
            <PresentationChoices label={ui("Print effects")}
              options={[{ id: "on", label: "On" }, { id: "off", label: "Off" }]}
              value={presentation.printEffects ? "on" : "off"}
              onChange={(value) => change({ printEffects: value === "on" })} />
          </div>
        ) : null}
          <div className="card-forge-printing-controls build-pair">
            <CreditFields presentation={presentation} printing={printing} onChange={change} />
            {styles.length ? (
              <PresentationChoices label={ui("Printing style")} translate={false}
                options={styles.map(({ style, disabled, reason }) => ({
                  id: style.id, disabled, reason,
                  label: style.id !== "match" ? style.label
                    : printing?.printing?.set ? `${ui("Current printing")} · ${printing.printing.set.toUpperCase()}` : ui("Current printing"),
                }))}
                value={presentation.style}
                onChange={(style) => change({ style, frame: null })} />
            ) : null}
            {selected && selected.style.frames.length > 1 ? (
              <PresentationChoices label={ui("Frame")} translate={false}
                options={[{ id: null, label: ui("Automatic") },
                  ...selected.frames.map((frame) => ({ id: frame.id, label: frame.label, disabled: !frame.supported, reason: frame.reason }))]}
                value={presentation.frame}
                onChange={(frame) => change({ frame })} />
            ) : null}
            <PresentationChoices label={ui("Border")} options={CARD_BORDER_COLORS} value={presentation.borderColor}
              onChange={(borderColor) => change({ borderColor })} />
            <PresentationChoices label={ui("Rarity")} options={CARD_RARITIES} value={presentation.rarity}
              onChange={(rarity) => change({ rarity })} />
          </div>
          <p className="build-credit">{ui("Card frames rendered by")}{" "}
            <a href="https://github.com/vishvananda/card-glint" target="_blank" rel="noopener noreferrer">{ui("card-glint")}</a>
          </p>
      </div>
    </BuildPopover>
  );
  return (
    <section className="card-forge-printing" aria-label={ui("Printing")}>
      <div className="build-heading">
        <h2>{ui("Card details")}</h2>
        <div className="build-heading-actions">
        {printingControls}
        {actions}
        {onExpand && <button type="button" className="build-quiet" aria-label={ui(expanded ? "Shrink preview" : "Expand preview")} onClick={onExpand}>
          {expanded ? <Minimize2 size={16} /> : <Maximize2 size={16} />}
        </button>}
        </div>
      </div>
      {children}
      <div className="card-forge-printing-card">
        <CardGlintLivePreview
          face={face}
          liveEnabled={previewEffects}
          presentation={presentation}
          overlay={editing && (paint => <CardInlineEditor {...paint} {...editing} draft={draft} faceIndex={faceIndex}
            onFooterClick={() => setPrintingOpen(true)} />)}
          onBorderClick={() => change({ borderColor: cyclePresentation(CARD_BORDER_COLORS, presentation.borderColor) })}
          onRarityClick={() => change({ rarity: cyclePresentation(CARD_RARITIES, presentation.rarity) })}
          labels={{
            border: ui("Change border color"),
            rarity: ui("Change rarity"),
            pending: ui("Preparing card preview..."),
            error: ui("Card preview unavailable. You can still edit the details."),
          }}
        />
      </div>
      {editing && <p className="build-hint">{ui("Click any part of the card to edit it.")}</p>}
    </section>
  );
}
