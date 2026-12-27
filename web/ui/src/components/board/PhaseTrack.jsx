import usePrioritySettings from "@/hooks/usePrioritySettings";
import { useLayoutEffect, useRef, useState } from "react";
import { Axe, BrushCleaning, CircleCheck, FlagTriangleRight, Layers, RotateCcwSquare, Shield, Sparkles, Sunrise, Sunset, Sword, Swords, Zap } from 'lucide-react';
import { useGame } from '@/context/GameContext';
import { useI18n } from '@/i18n/I18nContext';
import useUiText from '@/i18n/useUiText';
import { normalizePhaseStep, PHASE_TRACK } from '@/lib/constants';
import { COMBAT_STEPS, priorityStepKey, priorityStopMode, DEFAULT_PRIORITY_STOPS, UNSTOPPABLE_PHASES } from '@/lib/priority-stops';
import { playerDisplayName, samePlayerId } from '@/lib/player-display';
import TutorialAside from './TutorialAside';
import { DEFAULT_PLAYER_ACCENT, getPlayerAccent } from '@/lib/player-colors';

const combatLabels = {
  BeginCombat: 'Beginning', DeclareAttackers: 'Attackers', DeclareBlockers: 'Blockers',
  FirstStrikeDamage: 'First strike', CombatDamage: 'Damage', EndCombat: 'End',
};
const combatIcons = {
  BeginCombat: FlagTriangleRight, DeclareAttackers: Swords, DeclareBlockers: Shield,
  FirstStrikeDamage: Zap, CombatDamage: Sword, EndCombat: CircleCheck,
};

const COMBAT_PARTICIPATION = { DeclareAttackers: 'attackers', DeclareBlockers: 'blockers' };

// Each turn phase has its own icon; MTG has no official set.
const phaseIcons = {
  Untap: RotateCcwSquare, Upkeep: Sunrise, Draw: Layers, Main: Sparkles,
  Combat: Axe, Main2: Sparkles, End: Sunset, Cleanup: BrushCleaning,
};
const STOP_STATUS = { can_act: 'Stop when I can act' };
// The legend on the right of the strip: one sample dot per state, in the
// order a click cycles them.
const STOP_LEGEND = [['off', 'No stop'], ['can_act', 'Stop if I can act']];

// One icon per phase. Between the icon and its label sits one dot per player,
// bordered in that player's color: hollow = no stop on their turn, filled = stop if I can act.
export default function PhaseTrack({ compact = false, reserveCombatSpace = false }) {
  const { state, priorityStops = DEFAULT_PRIORITY_STOPS, cyclePriorityStop, priorityPolicy, playerAccentOverrides, surrenderRequested } = useGame();
  const priorityStatus = usePrioritySettings();
  const [previewCombat, setPreviewCombat] = useState(false);
  const bodyRef = useRef(null);
  const legendRef = useRef(null);
  // The legend starts at the same x as the mana symbols on the left edge of
  // the table. If that would run into the Untap icon (narrow layouts), it
  // stays in flow beside the track instead.
  const scheduleLegendMeasure = useRef(null);
  const hasLegend = Boolean(state?.players?.length);
  useLayoutEffect(() => {
    const body = bodyRef.current;
    const legend = legendRef.current;
    if (!body || !legend) return undefined;
    // Measure the symbols themselves, not their padded chips or container.
    const manaLeft = () => Math.min(...[...document.querySelectorAll('.mana-pool-chip :is(img, svg)')]
      .map(node => node.getBoundingClientRect()).filter(rect => rect.width > 0).map(rect => rect.left));
    const collides = () => {
      const icon = body.querySelector('.phase-track-stop-icon');
      return Boolean(icon && legend.getBoundingClientRect().right + 12 > icon.getBoundingClientRect().left);
    };
    const anchoredOffset = () => parseFloat(legend.style.getPropertyValue('--phase-legend-left') || 'NaN');
    const measure = () => {
      // Nothing moved: read only. Writes force extra full-board layouts, and
      // this runs after every state change.
      if (legend.dataset.anchored === 'true') {
        const left = manaLeft();
        if (Number.isFinite(left)
          && Math.abs(left - body.getBoundingClientRect().left - anchoredOffset()) < 0.5
          && !collides()) return;
      }
      legend.removeAttribute('data-anchored');
      legend.style.removeProperty('--phase-legend-left');
      if (!Number.isFinite(manaLeft())) return;
      legend.dataset.anchored = 'true';
      // Taking the legend out of flow can move both the track body and the
      // mana column, so settle the offset against the anchored layout.
      for (let pass = 0; pass < 3; pass += 1) {
        const offset = manaLeft() - body.getBoundingClientRect().left;
        if (Math.abs(offset - anchoredOffset()) < 0.5) break;
        legend.style.setProperty('--phase-legend-left', `${offset}px`);
      }
      if (collides()) {
        legend.removeAttribute('data-anchored');
        legend.style.removeProperty('--phase-legend-left');
      }
    };
    measure();
    // The mana column and the track can slide without resizing (re-renders,
    // transitions, late images and fonts), so re-measure after those too, at
    // most once per frame and just before paint, when layout is computed
    // anyway.
    let frame = 0;
    let disposed = false;
    const schedule = () => {
      if (disposed || frame) return;
      frame = requestAnimationFrame(() => { frame = 0; if (!disposed) measure(); });
    };
    scheduleLegendMeasure.current = schedule;
    const observer = new ResizeObserver(schedule);
    for (const node of [body, body.closest('.topbar-phase-shell'), body.closest('.topbar-phase-shell')?.parentElement, document.documentElement]) {
      if (node) observer.observe(node);
    }
    const events = ['transitionend', 'animationend', 'load'];
    // Card art and previews load and animate independently of the strip.
    const onLayoutEvent = event => {
      if (event.target.closest?.(".game-card, .battlefield-scene, [role=dialog], .hand-reveal-shell")) return;
      schedule();
    };
    for (const type of events) document.addEventListener(type, onLayoutEvent, true);
    document.fonts?.ready.then(schedule);
    return () => {
      disposed = true;
      scheduleLegendMeasure.current = null;
      observer.disconnect();
      for (const type of events) document.removeEventListener(type, onLayoutEvent, true);
      cancelAnimationFrame(frame);
    };
  }, [hasLegend, compact]);
  // Any render can move the mana column (a chip appears, a zone grows).
  useLayoutEffect(() => { scheduleLegendMeasure.current?.(); });
  const { t } = useI18n();
  const ui = useUiText();
  const active = state ? normalizePhaseStep(state.phase, state.step) : null;
  const realPlayers = Boolean(state?.players?.length);
  const players = realPlayers ? state.players : [{ id: state?.active_player ?? 0, name: 'Turn' }];
  // Turn order starting from the local seat, matching TableCore's rotation.
  const seat = Math.max(0, players.findIndex(player => Number(player.id) === Number(state?.perspective)));
  const turnPlayers = [...players.slice(seat), ...players.slice(0, seat)];
  const self = turnPlayers[0];
  const combatChoice = !surrenderRequested && ['attackers', 'blockers'].includes(state?.decision?.kind)
    ? state.decision.kind : null;
  const playerName = player => playerDisplayName(players, player);
  const accentOf = player => (getPlayerAccent(players, player.id, state?.perspective, playerAccentOverrides) || DEFAULT_PLAYER_ACCENT).hex;
  const ownsTurn = player => Number(state?.active_player) === Number(player.id);
  const hasPriority = player => state?.decision?.kind === "priority"
    && Number(state.decision.player) === Number(player.id);
  // Each player's own turn count: the second player's first turn is Turn 1.
  // Older engine builds only report the game-wide number; assume an even rotation.
  const turnCount = state?.active_player_turn
    ?? (state?.turn_number != null ? Math.ceil(state.turn_number / Math.max(1, players.length)) : null);
  const phaseLabel = (entry, kind) => kind === 'step' ? combatLabels[entry] : t(`game.track.${entry}`, null, entry);
  const openPriorityMenu = (event, key, player) => {
    event.preventDefault();
    event.stopPropagation();
    window.dispatchEvent(new CustomEvent('ironsmith:priority-menu', { detail: { phase: key, player: player.id } }));
  };

  const renderDot = (entry, kind, player, disabled) => {
    const key = `${kind}:${entry}`;
    const mode = priorityStopMode(priorityStops, key, player.id, state?.perspective);
    const label = phaseLabel(entry, kind);
    const timing = entry === 'DeclareAttackers' && (mode === 'can_act' || Number(player.id) !== Number(state?.perspective))
      ? 'After attackers are declared' : label;
    const status = STOP_STATUS[mode] || 'No stop';
    const name = realPlayers ? `${playerName(player)}'s turn` : 'Turn';
    const owner = realPlayers ? `${playerName(player)}: ` : '';
    return <button key={player.id} type="button" className="phase-track-player-stop" disabled={disabled}
      style={{ '--stop-accent': accentOf(player) }}
      data-stop-player={player.id} data-stop-phase={entry} data-stop={mode || 'off'}
      data-yield-target={priorityStatus?.yield?.mode === 'until' && priorityStatus.yield.key === key
        && Number(priorityStatus.yield.player) === Number(player.id) ? 'true' : undefined}
      data-active-turn={ownsTurn(player) ? 'true' : undefined}
      aria-label={`${owner}${label}: ${disabled ? 'No priority during untap' : status}`}
      aria-pressed={Boolean(mode)}
      title={`${timing} — ${name}: ${disabled ? 'No priority during untap' : `${status}. ${entry === 'Combat' ? 'Hover over Combat to set individual step stops. ' : ''}Click to toggle Stop if I can act. Right-click for future yields and advanced stops.`}`}
      onContextMenu={event => openPriorityMenu(event, key, player)}
      onClick={() => cyclePriorityStop?.(key, realPlayers ? player.id : undefined)} />;
  };

  const renderStop = (entry, kind) => {
    const key = `${kind}:${entry}`;
    const Icon = (kind === 'step' ? combatIcons : phaseIcons)[entry] || Sparkles;
    // Untap and cleanup take no stop, so they show no stop dots either.
    const unstoppable = kind === 'phase' && UNSTOPPABLE_PHASES.includes(entry);
    const disabled = !state || unstoppable;
    const label = phaseLabel(entry, kind);
    // Attackers and blockers icons double as the "stop when I have legal
    // attackers/blockers" toggle: glowing white while on (the default).
    const combatKind = kind === 'step' ? COMBAT_PARTICIPATION[entry] : null;
    const combatStopEnabled = combatKind
      && (combatKind === 'attackers' ? priorityStatus.stopWithAttackers : priorityStatus.stopWithBlockers) !== false;
    return <div className="phase-track-stop-button" data-stop-phase={entry} data-disabled={disabled ? 'true' : undefined}
      aria-expanded={entry === 'Combat' && kind === 'phase' ? active === 'Combat' || previewCombat : undefined}
      onContextMenu={disabled ? undefined : event => openPriorityMenu(event, key, self)}>
      {combatKind
        ? <button type="button" className="phase-track-combat-toggle" data-combat-skip={combatKind}
          aria-label={`Stop with legal ${combatKind}`} aria-pressed={combatStopEnabled} disabled={!state}
          title={`${label}: ${combatStopEnabled ? 'On' : 'Off'}. When on, stop to declare ${combatKind} whenever you have legal ${combatKind}, even with no combat stops set. When off, normal phase stop settings apply.${combatKind === 'attackers' ? ' With no combat stops set, declare no attackers automatically (required attacks still stop).' : ''}`}
          onClick={() => priorityPolicy?.setCombatParticipationStop(combatKind, !combatStopEnabled, state)}>
          <Icon className="phase-track-stop-icon" size={14} aria-hidden="true" />
        </button>
        : <Icon className="phase-track-stop-icon" size={14} aria-hidden="true" />}
      {unstoppable
        ? <span className="phase-track-player-stops" aria-hidden="true" />
        : <span className="phase-track-player-stops" role="group" aria-label={`${label} stops`}>
          {turnPlayers.map(player => renderDot(entry, kind, player, disabled))}
        </span>}
      <span className="phase-track-step-label">{label}</span>
    </div>;
  };

  const renderTrack = (entries, current, kind, concealed = false) => (
    <nav onMouseEnter={kind === 'step' ? () => setPreviewCombat(true) : undefined}
      className={`phase-track phase-track--sequence${kind === 'step' ? ' phase-track--combat' : ''}`}
      style={concealed ? { visibility: 'hidden', pointerEvents: 'none' } : undefined}
      aria-hidden={concealed || undefined} inert={concealed || undefined}
      data-rolling-out={kind === 'step' && concealed && rollingOut ? 'true' : undefined}
      data-compact={compact ? 'true' : 'false'} aria-label={kind === 'step' ? ui('Combat steps') : t('game.phaseTrack', null, 'Turn phases')}>
      <ol className="phase-track-steps">
        {entries.map((entry, index) => {
          const key = `${kind}:${entry}`;
          const currentEntry = entry === current;
          return <li key={key} className="phase-track-cell" data-phase-name={entry}
            onMouseEnter={entry === 'Combat' && kind === 'phase' ? () => setPreviewCombat(true) : undefined}
            data-phase-active={currentEntry ? 'true' : 'false'}
            data-phase-complete={entries.indexOf(current) > index ? 'true' : 'false'}
            aria-current={currentEntry ? 'step' : undefined}>
            {renderStop(entry, kind)}
          </li>;
        })}
      </ol>
    </nav>
  );

  const showCombat = active === 'Combat' || previewCombat;
  // Remember a hide that follows a showing, so the concealed track can roll
  // back up into the strip instead of vanishing (never on first render).
  const [shownBefore, setShownBefore] = useState(showCombat);
  const [rollingOut, setRollingOut] = useState(false);
  if (shownBefore !== showCombat) {
    setShownBefore(showCombat);
    setRollingOut(!showCombat);
  }
  return <div onMouseLeave={() => setPreviewCombat(false)}
    onBlur={event => { if (!event.currentTarget.contains(event.relatedTarget)) setPreviewCombat(false); }}
    onFocus={event => { if (event.target.closest?.('[data-phase-name="Combat"], .phase-track--combat')) setPreviewCombat(true); }}
    className="phase-track-group phase-track-group--players"
    data-player-count={turnPlayers.length}>
    <div className="phase-track-body" ref={bodyRef}>
      {realPlayers && <ul ref={legendRef} className="phase-track-legend" aria-label={ui('Players')}>
        {turnPlayers.map(player => <li key={player.id} className="phase-track-legend-player"
          style={{ '--stop-accent': accentOf(player) }} data-phase-player={player.id}
          data-active-turn={ownsTurn(player)} data-has-priority={hasPriority(player)}>
          <span className="phase-track-legend-dot" aria-hidden="true" />
          <span className="phase-track-player-name">{playerName(player)}</span>
          {ownsTurn(player) && <span className="phase-track-turn-cue">{turnCount != null ? ui('Turn {0}', { 0: turnCount }) : ui('Turn')}</span>}
          {hasPriority(player) && <span className="phase-track-priority-cue">{ui('Priority')}</span>}
        </li>)}
      </ul>}
      <div className="phase-track-tracks">
        {renderTrack(PHASE_TRACK, active, 'phase')}
        {(showCombat || reserveCombatSpace) && renderTrack(COMBAT_STEPS, priorityStepKey(state), 'step', !showCombat)}
      </div>
      {reserveCombatSpace && <TutorialAside accent={self ? accentOf(self) : undefined} legend={
        <div className="phase-track-guide">
          <ul className="phase-track-stop-legend" aria-label={ui('Stop dots under each phase')}
            title={ui('Each phase has one dot per player. Click a dot to toggle it; right-click for more.')}>
            {STOP_LEGEND.map(([mode, meaning]) => <li key={mode} className="phase-track-stop-legend-row">
              <span className="phase-track-stop-legend-sample" aria-hidden="true">
                <span className="phase-track-stop-legend-dot" data-stop={mode} />
              </span>
              <span className="phase-track-stop-legend-meaning">{ui(meaning)}</span>
            </li>)}
          </ul>
          {combatChoice && <div className="phase-combat-hint" role="status">
            <strong>{t(combatChoice === 'attackers' ? 'decision.chooseAttackers' : 'decision.chooseBlockers')}</strong>
            <span>{t(!samePlayerId(state.perspective, state.decision.player) ? 'decision.waitingForOpponent'
              : combatChoice === 'attackers' ? 'decision.attackersHint' : 'decision.blockersHint')}</span>
          </div>}
        </div>} />}
    </div>
  </div>;
}
