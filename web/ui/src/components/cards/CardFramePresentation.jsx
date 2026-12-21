import {cardFlavorSource} from '@/lib/card-flavor-source';
import useUiText from '@/i18n/useUiText';
import {memo,useLayoutEffect,useMemo} from 'react';
import CardGlintFrame from './CardGlintFrame';
import SimpleCardFrame from './SimpleCardFrame';
import CardFrameRules from './CardFrameRules';
import {cardFrameSnapshot} from '@/lib/card-frame-snapshot.mjs';
import {rulesSourceCard,rulesSourceFrame} from '@/lib/rules-source-frame';

// The inspector's rules are interactive within either rendered card surface.
// `inspector` marks the single inspected card, which may use the WebGL renderer.
export default function CardFramePresentation({card, ...props}) {
  // Priority and payment updates replace game objects even when their printed
  // faces are identical. Keep the expensive frame keyed by its visual inputs.
  return <Frame {...props} snapshot={cardFrameSnapshot(card)}
    allowScroll={Boolean(props.rulesView && card.has_granted_abilities)} />;
}

const Frame=memo(function Frame({snapshot,allowScroll,imageUrl,stackKey,faceIndex=0,rulesView,onActivate,highlighted,
  counters,badges,onReadyChange,inspector=false,pending=false,deferUpgrade=false,keywordHelpers=false,dealing=false,children}) {
  const ui=useUiText();
  const printable=useMemo(()=>JSON.parse(snapshot),[snapshot]);
  const source=rulesView ? cardFlavorSource(printable.card_faces?.[faceIndex]?.flavor_text ?? printable.flavor_text) : null;
  const fallbackCard=source ? {...printable,flavor_text:'',
    ...(printable.card_faces ? {card_faces:printable.card_faces.map((face,index)=>index===faceIndex?{...face,flavor_text:''}:face)} : {})} : printable;
  useLayoutEffect(()=>{onReadyChange?.(true);},[onReadyChange]);
  return <div className="card-frame-presentation" data-frame-presentation={rulesView?'inspector':'miniature'} data-render-ready="true" data-displayed-mana-cost={printable.card_faces?.[faceIndex]?.display_mana_cost ?? printable.display_mana_cost ?? printable.card_faces?.[faceIndex]?.mana_cost ?? printable.mana_cost}>
    <div className="card-frame-presentation__visual">
    {rulesSourceFrame(printable) ? <SimpleCardFrame allowScroll={allowScroll} card={rulesSourceCard(printable)}
      rulesContent={rulesView&&<CardFrameRules name={printable.name} rulesView={rulesView} onActivate={onActivate} highlighted={highlighted}/>}/>
    : <CardGlintFrame allowScroll={allowScroll} stackKey={stackKey} snapshot={snapshot} imageUrl={imageUrl} faceIndex={faceIndex} inspector={inspector} deferUpgrade={deferUpgrade} keywordHelpers={keywordHelpers}
      pending={pending} dealing={dealing} rulesView={rulesView} onActivate={onActivate} highlighted={highlighted}
      details={[counters,...(badges||[])].filter(Boolean).join(' · ')}
      fallback={glintFace=><SimpleCardFrame baked allowScroll={allowScroll} glintFace={glintFace} card={fallbackCard} imageUrl={imageUrl} faceIndex={faceIndex}
        details={[counters,...(badges||[])].filter(Boolean).join(' · ')}
        rulesContent={rulesView&&<CardFrameRules name={printable.name} rulesView={rulesView} onActivate={onActivate} highlighted={highlighted}/>}/>}/>}
    {source && <a className="card-frame-source-link" href={source.href} target="_blank" rel="noopener noreferrer"
      title={source.href} aria-label={ui('Open original post on {0}', { 0: source.host })}
      onPointerDown={event=>event.stopPropagation()} onClick={event=>event.stopPropagation()}>
      {ui('Original post · {0}', { 0: source.host })} <span aria-hidden="true">↗</span>
    </a>}
    {children}
    </div>
  </div>;
});
