import { useLayoutEffect, useRef, useState } from 'react';
import { cardFrameFaceIndex } from '@/lib/card-frame-snapshot.mjs';
import CardFramePresentation from './CardFramePresentation';

// Lay out the composition at inspector size. Only its finished presentation
// scales with the battlefield slot, including pixel-sized icons and borders.
// The hand exports these so a hovered card can grow to the very same size the
// table renders its frames at.
export const CARD_FRAME_RENDER_WIDTH = 380;
export const CARD_FRAME_RENDER_HEIGHT = 531;

const WIDTH = CARD_FRAME_RENDER_WIDTH;
const HEIGHT = CARD_FRAME_RENDER_HEIGHT;

// A landscape frame (a battle, a plane) passes its own composition size.
export default function MiniatureCardFrame({ card, imageUrl, stackKey, faceIndex=cardFrameFaceIndex(card, imageUrl), renderWidth=WIDTH, renderHeight=HEIGHT, pending=false, deferUpgrade=false, keywordHelpers=false, dealing=false }) {
  const host = useRef(null);
  const [scale, setScale] = useState(0);
  useLayoutEffect(() => {
    const observer = new ResizeObserver(([entry]) => {
      setScale(Math.min(entry.contentRect.width / renderWidth, entry.contentRect.height / renderHeight));
    });
    observer.observe(host.current);
    return () => observer.disconnect();
  }, [renderWidth, renderHeight]);
  return <div ref={host} className="battlefield-prepared-frame" style={{position:'absolute',inset:0,zIndex:1,pointerEvents:'none',overflow:'hidden'}}
    aria-hidden={keywordHelpers?undefined:'true'} inert={!keywordHelpers}>
    <div className="battlefield-prepared-frame__composition" style={{
      // Never 'visible': that would show the frame through a hidden ancestor,
      // such as the stack slot a dropped card is still flying to.
      width: renderWidth, height: renderHeight,
      position:'absolute',left:'50%',top:'50%',
      transform: `translate(-50%, -50%) scale(${scale})`, transformOrigin:'center', visibility: scale > 0 ? undefined : 'hidden',
    }}>
      <CardFramePresentation stackKey={stackKey} card={card} imageUrl={imageUrl} pending={pending} faceIndex={faceIndex} deferUpgrade={deferUpgrade} keywordHelpers={keywordHelpers} dealing={dealing}/>
    </div>
  </div>;
}
