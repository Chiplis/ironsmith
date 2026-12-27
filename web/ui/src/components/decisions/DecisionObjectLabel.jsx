import { useContext, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { useGame } from '@/context/GameContext';
import ZoneIcon from '@/components/board/ZoneIcon';
import { buildObjectLocationById, decisionObjectLocation } from '@/lib/decision-object-meta';
import { getPlayerAccent } from '@/lib/player-colors';
import useUiText from '@/i18n/useUiText';
import { useTranslatedCardName } from '@/i18n/useTranslatedCardName';
import NamedCardFrame from '@/components/cards/NamedCardFrame';
import { StripCardNames } from './strip-card-names';

function FrameTitle({ name }) {
  const title = useTranslatedCardName(name);
  return <span aria-hidden="true" className="decision-frame-title"><FittedName>{title}</FittedName></span>;
}

// Measure at the preferred size so names can grow again when the strip widens.
function FittedName({ children }) {
  const ref = useRef(null);
  useLayoutEffect(() => {
    const box = ref.current;
    const text = box.firstElementChild;
    const fit = () => {
      const width = box.clientWidth;
      if (width < 2) return;
      text.style.removeProperty("font-size");
      const natural = text.getBoundingClientRect().width;
      if (natural > width) {
        const size = parseFloat(getComputedStyle(text).fontSize);
        text.style.fontSize = `${size * (width - 1) / natural}px`;
      }
    };
    fit();
    const observer = new ResizeObserver(fit);
    observer.observe(box);
    document.fonts?.addEventListener("loadingdone", fit);
    return () => {
      observer.disconnect();
      document.fonts?.removeEventListener("loadingdone", fit);
    };
  }, [children]);
  return <span className="decision-name-fit" ref={ref}><span>{children}</span></span>;
}

// Library searches can offer hundreds of cards. Load only nearby frames.
function ChoiceFrame({ name }) {
  const ref = useRef(null);
  const [visible, setVisible] = useState(false);
  useEffect(() => {
    const observer = new IntersectionObserver(([entry]) => setVisible(entry.isIntersecting),
      { root: ref.current.closest(".desktop-decision-window__body"), rootMargin: "180px" });
    observer.observe(ref.current);
    return () => observer.disconnect();
  }, []);
  return <span className="decision-choice-frame" ref={ref} aria-hidden="true">
    {visible && <NamedCardFrame name={name} />}
  </span>;
}

export default function DecisionObjectLabel({ objectId, object, children, nameOnly = false, count = 1, selectedCount = 0 }) {
  const { state, playerAccentOverrides } = useGame();
  const ui = useUiText();
  const locations = useMemo(() => buildObjectLocationById(state), [state]);
  const location = decisionObjectLocation(locations, objectId, object);
  const names = useContext(StripCardNames);
  const name = names && objectId != null && (object?.name || names.get(String(objectId)));
  const frame = name && !/^(hidden card|face.down|object #?\d+)/i.test(name)
    ? <ChoiceFrame name={name} /> : null;
  // Keep action text readable beside its card when it describes more than a name.
  const detailed = frame && !nameOnly && object.description && object.description !== name;
  const label = nameOnly || (frame && !detailed) ? <FittedName>{children}</FittedName> : children;
  if (!location && !frame) return label;
  const playerName = id => state?.players?.find(player => String(player.id) === String(id))?.name || `Player ${id}`;
  const color = id => id == null ? undefined : getPlayerAccent(state?.players, id, state?.perspective, playerAccentOverrides)?.hex;
  const differentController = location?.owner != null && location.controller != null
    && String(location.owner) !== String(location.controller);
  const zoneName = location && ui(location.zone[0].toUpperCase() + location.zone.slice(1));
  const description = [zoneName,
    location?.owner != null && ui('Owner: {0}', { 0: playerName(location.owner) }),
    differentController && ui('Controller: {0}', { 0: playerName(location.controller) }),
  ].filter(Boolean).join(' · ');
  return <span className="decision-object-label" style={{ '--decision-object-controller': differentController ? color(location.controller) : undefined }}>
    {frame}
    {detailed && <FrameTitle name={name} />}
    <span className={`decision-object-label-text${nameOnly ? ' decision-object-name' : ''}`}>{label}</span>
    {count > 1 && <span className="decision-object-count" aria-label={selectedCount ? ui('{0} copies, {1} selected', { 0: count, 1: selectedCount }) : ui('{0} copies', { 0: count })}>
      {/* Compact "1/3" once copies are picked: panel rows also hold Submit and
          the remove button, and a wordy count squeezed the name to a sliver. */}
      {selectedCount > 0 ? <><span className="decision-object-selected-count">{selectedCount}</span>/{count}</> : `x${count}`}
    </span>}
    {location && <span className="decision-object-zone" style={{ color: color(location.owner) }} title={description} role="img" aria-label={description}>
      <ZoneIcon zone={location.zone} />
    </span>}
  </span>;
}
