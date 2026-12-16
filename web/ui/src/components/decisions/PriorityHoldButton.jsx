import { useLayoutEffect, useRef } from 'react';
import { Timer } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { useGame } from '@/context/GameContext';
import useUiText from '@/i18n/useUiText';
import usePriorityHoverPause from '@/hooks/usePriorityHoverPause';
import { priorityWindowElapsed } from '@/lib/priority-stops';

export default function PriorityHoldButton({ className = '', disabled = false }) {
  const ui = useUiText();
  const { postActionPriorityWindow: window, holdPostActionPriority } = useGame();
  const buttonRef = useRef(null);
  const hoverPause = usePriorityHoverPause({ enabled: !disabled, requireMovement: true });
  useLayoutEffect(() => {
    if (!window || !buttonRef.current) return;
    const button = buttonRef.current;
    const elapsed = priorityWindowElapsed(window, performance.now());
    for (const animation of button.querySelector('.priority-hold-window-fill').getAnimations()) {
      // The compositor can advance while React commits a pause. Keep the
      // painted progress and pace the rest to the controller's deadline.
      const shown = Math.min(window.duration, Math.max(animation.currentTime ?? 0, elapsed));
      if (window.startedAt === null || window.pausedAt != null || shown === window.duration) {
        animation.pause();
      } else {
        animation.playbackRate = (window.duration - shown) / (window.duration - elapsed);
        animation.play();
      }
      animation.currentTime = shown;
    }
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
  const label = <><Timer size={16} aria-hidden="true" /><span>{ui('Countdown')}</span></>;
  return (
    <Button
      ref={buttonRef}
      key={window.id}
      type="button"
      className={`decision-main-button priority-hold-window ${className}`}
      disabled={disabled}
      aria-label={ui('Countdown')}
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
