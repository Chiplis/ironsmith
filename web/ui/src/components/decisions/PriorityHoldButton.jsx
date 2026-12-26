import { useLayoutEffect, useRef } from 'react';
import { Timer } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { useGame } from '@/context/GameContext';
import useUiText from '@/i18n/useUiText';
import usePriorityHoverPause from '@/hooks/usePriorityHoverPause';
import { priorityWindowElapsed } from '@/lib/priority-stops';
import { rewindPriorityDrain } from '@/lib/priority-drain';

export default function PriorityHoldButton({ className = '', disabled = false }) {
  const ui = useUiText();
  const { postActionPriorityWindow: window, holdPostActionPriority } = useGame();
  const buttonRef = useRef(null);
  // Keep clicks available even when there is no play and hovering cannot pause.
  const hoverPause = usePriorityHoverPause({ enabled: !disabled && !window?.noPlay, requireMovement: true });
  const windowRef = useRef(window);
  useLayoutEffect(() => {
    windowRef.current = window;
    if (!window || !buttonRef.current) return;
    const button = buttonRef.current;
    const syncFill = () => {
      const current = windowRef.current;
      if (!current || !button.isConnected) return;
      const elapsed = priorityWindowElapsed(current, performance.now());
      for (const animation of button.querySelector('.priority-hold-window-fill').getAnimations()) {
        if (rewindPriorityDrain(animation, current, syncFill)) continue;
        // The compositor can advance while React commits a pause. Keep the
        // painted progress and pace the rest to the controller's deadline.
        const shown = Math.min(current.duration, Math.max(animation.currentTime ?? 0, elapsed));
        if (current.startedAt === null || current.pausedAt != null || shown === current.duration) {
          animation.pause();
        } else {
          animation.playbackRate = (current.duration - shown) / (current.duration - elapsed);
          animation.play();
        }
        animation.currentTime = shown;
      }
    };
    syncFill();
    const fitLabel = () => {
      button.style.removeProperty('--hold-label-size');
      const text = button.querySelector('.priority-hold-window-label > span');
      if (!text) return;
      const style = getComputedStyle(button);
      const available = button.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight) - 23;
      const baseSize = parseFloat(style.fontSize) * 0.9;
      text.style.fontSize = `${baseSize}px`;
      const ratio = Math.min(1, Math.max(0.55, available / Math.max(1, text.scrollWidth)));
      text.style.removeProperty('font-size');
      button.style.setProperty('--hold-label-size', `${baseSize * ratio}px`);
    };
    fitLabel();
    const observer = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(fitLabel);
    observer?.observe(button);
    return () => observer?.disconnect();
  }, [window, ui]);
  if (!window) return null;
  const label = <><Timer size={16} aria-hidden="true" /><span>{ui('Respond?')}</span></>;
  return (
    <Button
      ref={buttonRef}
      key={window.id}
      type="button"
      className={`decision-main-button priority-hold-window ${className}`}
      disabled={disabled}
      aria-label={ui('Respond?')}
      title={ui('Keep priority instead of passing automatically')}
      {...hoverPause}
      onClick={holdPostActionPriority}
      style={{ '--hold-duration': `${window.duration}ms`, animationPlayState: window.startedAt === null || window.pausedAt != null ? 'paused' : 'running' }}
    >
      <span className="priority-hold-window-label">{label}</span>
      <span className="priority-hold-window-fill" aria-hidden="true">{label}</span>
    </Button>
  );
}
