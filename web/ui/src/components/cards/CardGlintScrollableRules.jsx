import {useEffect,useRef,useState} from 'react';
import {renderCardGlintRulesBackdrop} from '@/lib/card-glint/session.mjs';
import useCardRulesFit from './useCardRulesFit';
import CardFrameRules from './CardFrameRules';
import '@/styles/card-typography.css';

export default function CardGlintScrollableRules({result,allowScroll,rulesView,onActivate,highlighted,name}) {
  const canvas=useRef(null),scroll=useCardRulesFit(result,{allowScroll});
  const [painted,setPainted]=useState(null);
  useEffect(()=>{
    // The main canvas already is the empty backdrop when the painter could
    // not fit the text. Show the fitted controls on that same first paint.
    if(result.rulesOmitted)return;
    let cancelled=false;
    renderCardGlintRulesBackdrop(result).then(backdrop=>{
      if(cancelled)return;
      const target=canvas.current;
      target.width=backdrop.width;target.height=backdrop.height;
      target.getContext('2d').drawImage(backdrop,0,0);
      scroll.current.scrollTop=0;
      setPainted(result);
    }).catch(error=>console.error('[card-glint] Rules backdrop failed',error));
    return()=>{cancelled=true;};
  },[result,scroll]);
  const {api,face}=result,rects=api.faceRects(face);
  const walker=api.faceFrame(face).startsWith('planeswalker');
  const [x,y,w,h]=rects.rules;
  const inset=walker?40/488:0;
  // Keep the curved lower border and the printed stats outside the scrollbar.
  const bottom=face.loyalty!=null||face.power!=null||face.defense!=null
    ? Math.min(y+h,rects.stats[1]) : y+h;
  const ready=result.rulesOmitted||painted===result;
  return <div className="card-glint-scrollable" style={{visibility:ready?'visible':'hidden'}}>
    {!result.rulesOmitted&&<canvas ref={canvas} aria-hidden="true"/>}
    <div ref={scroll} className="card-glint-scrollable__rules" data-scroll={allowScroll} aria-label={`${name} abilities`}
      style={{left:`${(x+inset)*100}%`,top:`${(y+8/680)*100}%`,width:`${(w-inset)*100}%`,height:`${(bottom-y-12/680)*100}%`}}>
      <CardFrameRules name={name} rulesView={rulesView} onActivate={onActivate} highlighted={highlighted}/>
      {face.rulesParagraphs?.filter(p=>p.role==='flavor').map((p,i)=>
        <p key={i} className="simple-card-frame__flavor">{p.runs.map(run=>run.text).join('')}</p>)}
    </div>
  </div>;
}
