import { useEffect, useLayoutEffect, useRef, useSyncExternalStore } from 'react';
import { BookOpen, Check, X } from 'lucide-react';
import { useGame } from '@/context/GameContext';
import useUiText from '@/i18n/useUiText';
import {
  TUTORIAL_STEPS, closeTutorial, getTutorial, goToTutorialStep, markTutorialStepDone,
  startTutorial, subscribeTutorial, tutorialSeats,
} from '@/lib/tutorial';

// Reserve space for the tutorial only while it is open.
export default function TutorialAside({ accent }) {
  const ui = useUiText();
  const { state, priorityStops, automatedSeats, toggleAutomatedSeat } = useGame();
  const tutorial = useSyncExternalStore(subscribeTutorial, getTutorial);
  const active = tutorial.mode === 'active';
  const seats = active ? tutorialSeats(state) : null;
  const step = TUTORIAL_STEPS[tutorial.step];
  const done = tutorial.done.includes(tutorial.step);
  const seenRef = useRef(false);
  const automatedRef = useRef(false);

  useEffect(() => {
    if (!active) {
      seenRef.current = false;
      automatedRef.current = false;
      return;
    }
    if (!seats) {
      // Another game replaced the practice table: the steps no longer apply.
      if (seenRef.current) closeTutorial();
      return;
    }
    seenRef.current = true;
    // The opponent plays itself, so the learner never has to switch seats.
    if (!automatedRef.current) {
      automatedRef.current = true;
      if (!automatedSeats?.has(Number(seats.opponent.id))) toggleAutomatedSeat?.(seats.opponent.id);
    }
    if (step.done && !done && step.done(state, seats, priorityStops)) markTutorialStepDone(tutorial.step);
  });

  // The mana payment window lies over the strip up to the action column, but
  // stops at this box while a tutorial step is being read in it.
  const asideRef = useRef(null);
  const tutorialOpen = tutorial.mode !== 'idle';
  useLayoutEffect(() => {
    const divider = asideRef.current?.closest('.table-phase-divider');
    if (!divider || !tutorialOpen) return undefined;
    divider.dataset.tutorialOpen = 'true';
    return () => { delete divider.dataset.tutorialOpen; };
  }, [tutorialOpen]);
  useLayoutEffect(() => {
    const aside = asideRef.current;
    const divider = aside?.closest('.table-phase-divider');
    if (!divider) return undefined;
    const measure = () => {
      const hidden = aside.getClientRects().length === 0;
      const reserve = hidden ? 0
        : Math.max(0, Math.ceil(divider.getBoundingClientRect().right - aside.getBoundingClientRect().left));
      divider.style.setProperty('--phase-aside-reserve', `${reserve}px`);
      if (hidden) divider.dataset.asideHidden = 'true';
      else delete divider.dataset.asideHidden;
    };
    measure();
    const observer = new ResizeObserver(measure);
    for (const node of [aside, divider, aside.closest('.phase-track-body'), aside.closest('.topbar-phase-shell')]) if (node) observer.observe(node);
    return () => {
      observer.disconnect();
      divider.style.removeProperty('--phase-aside-reserve');
      delete divider.dataset.asideHidden;
    };
  }, [tutorialOpen]);

  const style = { '--stop-accent': accent };
  if (tutorial.mode === 'idle') {
    return null;
  }

  if (!active) {
    const loading = tutorial.mode === 'loading';
    const players = state?.players || [];
    return <div ref={asideRef} className="phase-track-aside" data-mode="prompt" style={style}>
      <section className="tutorial-card" aria-label={ui('Tutorial')}>
        <h2 className="tutorial-title"><BookOpen size={12} aria-hidden="true" />{ui('Start tutorial?')}</h2>
        <div className="tutorial-main">
        <div className="tutorial-body" role={tutorial.error ? 'alert' : undefined}>
          <p>{ui(tutorial.error || 'A short practice game replaces the current table and shows you how to play here.')}</p>
        </div>
        <div className="tutorial-actions">
          <button type="button" className="tutorial-action" data-primary="true" disabled={loading} autoFocus
            onClick={() => void startTutorial(players[0]?.name, players[1]?.name)}>
            {ui(loading ? 'Loading' : 'Start')}
          </button>
          <button type="button" className="tutorial-action" disabled={loading} onClick={closeTutorial}>{ui('Not now')}</button>
        </div>
        </div>
      </section>
    </div>;
  }

  const last = tutorial.step === TUTORIAL_STEPS.length - 1;
  const waiting = Boolean(step.done) && !done;
  return <div ref={asideRef} className="phase-track-aside" data-mode="active" style={style}>
    <section className="tutorial-card" aria-label={ui('Tutorial')}>
      <h2 className="tutorial-title">
        <span className="tutorial-count">{tutorial.step + 1}/{TUTORIAL_STEPS.length}</span>
        {ui(step.title)}
        {done && <Check className="tutorial-done" size={12} aria-label={ui('Done')} />}
      </h2>
      <div className="tutorial-main">
      <div className="tutorial-body" aria-live="polite">
        <p>{ui(step.body, { 0: seats?.opponent?.name || 'Bob' })}</p>
      </div>
      <div className="tutorial-actions">
        <button type="button" className="tutorial-action" disabled={tutorial.step === 0}
          onClick={() => goToTutorialStep(tutorial.step - 1)}>{ui('Back')}</button>
        <button type="button" className="tutorial-action" data-primary={waiting ? undefined : 'true'}
          onClick={() => (last ? closeTutorial() : goToTutorialStep(tutorial.step + 1))}>
          {ui(last ? 'Finish' : waiting ? 'Skip' : 'Next')}
        </button>
        <button type="button" className="tutorial-action tutorial-exit" aria-label={ui('Exit tutorial')} title={ui('Exit tutorial')}
          onClick={closeTutorial}>
          <X size={11} aria-hidden="true" />
        </button>
      </div>
      </div>
    </section>
  </div>;
}
