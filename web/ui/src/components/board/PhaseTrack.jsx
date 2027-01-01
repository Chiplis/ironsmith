import usePrioritySettings from "@/hooks/usePrioritySettings";
import { useState } from "react";
import { Axe, BrushCleaning, CircleCheck, FlagTriangleRight, Layers, RotateCcwSquare, Shield, Sparkles, Sunrise, Sunset, Sword, Swords, Zap } from 'lucide-react';
import { useGame } from '@/context/GameContext';
import { useI18n } from '@/i18n/I18nContext';
import useUiText from '@/i18n/useUiText';
import { normalizePhaseStep, PHASE_TRACK } from '@/lib/constants';
import { COMBAT_STEPS, priorityStepKey, priorityStopMode, DEFAULT_PRIORITY_STOPS, UNSTOPPABLE_PHASES } from '@/lib/priority-stops';
import { playerDisplayName } from '@/lib/player-display';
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
// One icon per phase. Between the icon and its label sits one dot per player,
// bordered in that player's color: hollow = no stop on their turn, filled = stop if I can act.
export default function PhaseTrack({ compact = false, reserveCombatSpace = false }) {
  const { state, priorityStops = DEFAULT_PRIORITY_STOPS, cyclePriorityStop, priorityPolicy, playerAccentOverrides } = useGame();
  const priorityStatus = usePrioritySettings();
  const [previewCombat, setPreviewCombat] = useState(false);
  const { t } = useI18n();
  const ui = useUiText();
  const active = state ? normalizePhaseStep(state.phase, state.step) : null;
  const realPlayers = Boolean(state?.players?.length);
  const players = realPlayers ? state.players : [{ id: state?.active_player ?? 0, name: 'Turn' }];
  // Turn order starting from the local seat, matching TableCore's rotation.
  const seat = Math.max(0, players.findIndex(player => Number(player.id) === Number(state?.perspective)));
  const turnPlayers = [...players.slice(seat), ...players.slice(0, seat)];
  const self = turnPlayers[0];
  const playerName = player => playerDisplayName(players, player);
  const accentOf = player => (getPlayerAccent(players, player.id, state?.perspective, playerAccentOverrides) || DEFAULT_PLAYER_ACCENT).hex;
  const ownsTurn = player => Number(state?.active_player) === Number(player.id);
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
        ? <button type="button" className="phase-track-combat-toggle phase-medallion" data-combat-skip={combatKind}
          aria-label={`Stop with legal ${combatKind}`} aria-pressed={combatStopEnabled} disabled={!state}
          title={`${label}: ${combatStopEnabled ? 'On' : 'Off'}. When on, stop to declare ${combatKind} whenever you have legal ${combatKind}, even with no combat stops set. When off, normal phase stop settings apply.${combatKind === 'attackers' ? ' With no combat stops set, declare no attackers automatically (required attacks still stop).' : ''}`}
          onClick={() => priorityPolicy?.setCombatParticipationStop(combatKind, !combatStopEnabled, state)}>
          <Icon className="phase-track-stop-icon" size={14} aria-hidden="true" />
        </button>
        : <span className="phase-medallion">
          <Icon className="phase-track-stop-icon" size={14} aria-hidden="true" />
        </span>}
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
    style={{ "--phase-accent": accentOf(players.find(ownsTurn) ?? self) }}
    data-player-count={turnPlayers.length}>
    <div className="phase-track-body">
      <div className="phase-track-tracks">
        {renderTrack(PHASE_TRACK, active, 'phase')}
        {(showCombat || reserveCombatSpace) && renderTrack(COMBAT_STEPS, priorityStepKey(state), 'step', !showCombat)}
      </div>
      {realPlayers && reserveCombatSpace && (
        <div className="phase-stop-key" role="group" aria-label={ui('Stop dots under each phase')}
          title={ui('Each phase has one dot per player. Click a dot to toggle it; right-click for more.')}>
          <span data-stop="off">{ui('No stop')}</span>
          <span data-stop="can_act">{ui('Stop if I can act')}</span>
        </div>
      )}
      {reserveCombatSpace && <TutorialAside accent={self ? accentOf(self) : undefined} />}
    </div>
  </div>;
}
