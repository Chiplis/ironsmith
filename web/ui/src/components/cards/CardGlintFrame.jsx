import {Component,createRef,useEffect,useLayoutEffect,useMemo,useRef,useState} from 'react';
import {cardGlintFace} from '@/lib/card-glint/card.mjs';
import {prepareCardTextMotion} from '@/lib/card-glint/text-motion.mjs';
import {renderCardGlint,peekCardGlintFrame,renderCardGlintWithoutRules} from '@/lib/card-glint/session.mjs';
import {HIDDEN_CARD_BACK_IMAGE_URL,peekScryfallPrintingMetadata,resolveScryfallPrintingMetadata} from '@/lib/scryfall';
import CardGlintInteractions,{CardGlintRuleHelpers} from './CardGlintInteractions';
import CardGlintScrollableRules from './CardGlintScrollableRules';
import {cardGlintRegions,cardGlintActionsCovered,cardGlintRulesFontSize} from '@/lib/card-glint/interactions.mjs';
import {cardPresentation} from '@/lib/card-glint/printing-choices.mjs';
import useCardGlintLive from './useCardGlintLive';
import useBattlefieldAppearance from '@/hooks/useBattlefieldAppearance';

// Draws `source` into `target` at the target's layout width in device pixels,
// never above the source's own resolution. Large reductions halve first so
// every step stays within what smoothed drawImage samples cleanly.
function paintDisplayCanvas(target, source, previousWidth) {
  if (!target || !source?.width || !source.height) return;
  const layoutWidth = target.clientWidth;
  const ratio = typeof window === 'undefined' ? 1 : window.devicePixelRatio || 1;
  const width = layoutWidth > 0 ? Math.min(source.width, Math.ceil(layoutWidth * ratio)) : source.width;
  const height = Math.max(1, Math.round(width * source.height / source.width));
  // ResizeObserver reports the initial size even if the layout effect just
  // painted it. Avoid uploading the same stack frame twice on arrival.
  if (previousWidth === width && target.width === width && target.height === height) return width;
  let step = source;
  while (step.width > width * 2) {
    const half = document.createElement('canvas');
    half.width = Math.ceil(step.width / 2); half.height = Math.ceil(step.height / 2);
    const context = half.getContext('2d');
    context.imageSmoothingQuality = 'high';
    context.drawImage(step,0,0,half.width,half.height);
    step = half;
  }
  if (target.width !== width || target.height !== height) {target.width = width; target.height = height;}
  const context = target.getContext('2d');
  context.clearRect(0,0,width,height);
  context.imageSmoothingEnabled = true;
  context.imageSmoothingQuality = 'high';
  context.drawImage(step,0,0,width,height);
  return width;
}

function sameContent(a,b,allowColorChange) {
  return a.name === b.name && a.layout === b.layout && a.typeLine === b.typeLine
    && a.rulesText === b.rulesText && a.manaSymbols.join() === b.manaSymbols.join()
    && a.power === b.power && a.toughness === b.toughness
    && a.loyalty === b.loyalty && a.defense === b.defense
    && a.reverseStats?.power === b.reverseStats?.power && a.reverseStats?.toughness === b.reverseStats?.toughness
    && (allowColorChange || (a.currentColors ?? a.colors).join() === (b.currentColors ?? b.colors).join())
    && a.faces?.length === b.faces?.length
    && (!a.faces || a.faces.every((part,index)=>sameContent(part,b.faces[index],allowColorChange)));
}

function canRetainFrame(previous,next) {
  if (!previous || previous.stackKey !== next.stackKey || previous.faceIndex !== next.faceIndex) return false;
  // A printing can fill in the subtype or printed colors of a sparse hand
  // snapshot. The game content is unchanged when only that lookup settled.
  if (previous.card === next.card) return true;
  return previous.card.id === next.card.id && previous.card.stable_id === next.card.stable_id
    && sameContent(previous.face,next.face,Boolean(next.stackKey));
}

// Measure the *previous* DOM before React replaces it. Printing metadata can
// change the fallback's wrapping in the very commit that installs the canvas.
class FrameFallback extends Component {
  root=createRef();
  state={dealing:this.props.dealing && !this.props.result};

  componentDidMount(){
    // Keep a cold deal independent of engine startup. Slow or missing assets
    // must never keep the readable hand out of reach.
    if(this.state.dealing)this.timeout=setTimeout(()=>this.setState({dealing:false}),4000);
  }

  getSnapshotBeforeUpdate(previous) {
    const {result,animate,name}=this.props;
    if(!this.root.current || previous.result || !result || !animate || name!==previous.name
      || window.matchMedia('(prefers-reduced-motion: reduce)').matches)return null;
    try {
      return prepareCardTextMotion(this.root.current,result);
    } catch(error) {
      // An unsupported printing must never block the finished renderer.
      console.warn('[card-glint] Text motion unavailable',error);
      return null;
    }
  }

  componentDidUpdate(previous,_,start) {
    if(this.state.dealing && (!this.props.dealing || this.props.result)){
      clearTimeout(this.timeout);
      this.setState({dealing:false});
    }
    if(this.props.result!==previous.result || !this.props.animate)this.cancel?.();
    if(start)this.cancel=start(()=>{this.cancel=null;});
  }

  componentWillUnmount(){clearTimeout(this.timeout);this.cancel?.();}

  render(){
    if(this.props.result)return null;
    if(this.state.dealing && this.props.dealing)return <div className="hand-card-dealing">
      <img src={HIDDEN_CARD_BACK_IMAGE_URL} alt="" draggable={false}/>
      <strong>{this.props.name}</strong>
    </div>;
    return <div className="card-frame-fallback" ref={this.root}>{this.props.children}</div>;
  }
}

// In the inspector, a card with Build choices is drawn by the WebGL renderer
// over its static face, which still provides the interaction regions.
export default function CardGlintFrame({snapshot,imageUrl,stackKey,faceIndex=0,fallback,allowScroll=false,rulesView,onActivate,highlighted,details,inspector=false,pending=false,deferUpgrade=false,keywordHelpers=false,dealing=false}) {
  const canvas = useRef(null), [finished,setFinished] = useState(null), [metadata,setMetadata] = useState(null);
  const interactive=Boolean(rulesView);
  const [displayWidth,setDisplayWidth] = useState(null);
  useLayoutEffect(() => {
    if (!allowScroll) return;
    const host=canvas.current?.parentElement?.parentElement;
    if (!host) return;
    // Layout width, not the on-screen box: a preview that is still growing out
    // of its card is transformed small, and ResizeObserver never reports a
    // transform, so a width read mid-animation would stick.
    const measure=()=>setDisplayWidth(host.offsetWidth||host.getBoundingClientRect().width);
    const observer=new ResizeObserver(measure);observer.observe(host);measure();
    return ()=>observer.disconnect();
  }, [allowScroll]);
  const card = useMemo(() => JSON.parse(snapshot), [snapshot]);
  const cachedPrinting = peekScryfallPrintingMetadata(imageUrl);
  const printing = cachedPrinting !== undefined ? cachedPrinting
    : metadata?.imageUrl === imageUrl ? metadata?.printing : undefined;
  // A hand or hover preview already has an interactive DOM fallback. A
  // provisional canvas followed by the real printing would reveal it twice.
  const waitForPrinting = inspector || (!interactive && !stackKey);
  useEffect(() => {
    if (!imageUrl || cachedPrinting !== undefined) return;
    let cancelled = false;
    const grace = waitForPrinting ? null : setTimeout(() => setMetadata({imageUrl,printing:null}), 2000);
    resolveScryfallPrintingMetadata(imageUrl).then(printing => {if (!cancelled) setMetadata({imageUrl,printing});})
      .catch(() => {if (!cancelled) setMetadata({imageUrl,printing:null});})
      .finally(() => clearTimeout(grace));
    return () => {cancelled = true; clearTimeout(grace);};
  }, [imageUrl,cachedPrinting,waitForPrinting]);
  const request = useMemo(()=>({card,stackKey,faceIndex,face:cardGlintFace(card,{imageUrl,faceIndex,printing})}),
    [card,stackKey,imageUrl,faceIndex,printing]);
  const {face} = request;
  const framePending = pending || printing === undefined;
  useLayoutEffect(() => {
    if (framePending) return undefined;
    let cancelled = false;
    const complete = result => {if (!cancelled) setFinished({face,result});};
    const cached = peekCardGlintFrame(face);
    if (cached) {complete(cached);return;}
    renderCardGlint(face).catch(error=>{
      if (!cancelled && interactive && error.message==='Magic rules text does not fit the available area.')
        return renderCardGlintWithoutRules(face);
      throw error;
    }).then(complete).catch(error => {
      if (!cancelled) {console.error('[card-glint] Card render failed',face.name,error); setFinished({face,error});}
    });
    return () => {cancelled = true;};
  }, [face,framePending,interactive]);
  // A warmed face is ready on its first render. Mounting the text fallback
  // before the layout effect paints this cache hit needlessly runs its fitter.
  const exact = framePending ? undefined : finished?.face === face ? finished.result : peekCardGlintFrame(face);
  const error = finished?.face === face ? finished.error : undefined;
  // Composition continues during interaction. Pin the surface that was
  // actually visible (including a cold fallback), never a pending upgrade.
  const candidate = useMemo(()=>({request,result:exact}),[request,exact]);
  const [displayed,setDisplayed] = useState(candidate);
  const retain = !error && (!exact || deferUpgrade) && canRetainFrame(displayed?.request,request);
  // Invalidate obsolete rules immediately. The new rules can paint even
  // while held, since replacing obsolete content is not a cosmetic upgrade.
  const next = retain ? displayed : exact ? candidate : null;
  if (next !== displayed) setDisplayed(next);
  const {request:shown,result} = next ?? candidate;
  const updating = Boolean(stackKey && !exact && result);
  const liveColors = face.currentColors ?? face.colors;
  const changingColor = updating && liveColors.join() !== (shown.face.currentColors ?? shown.face.colors).join();
  // The painted texture is the inspector tier (732px wide). Showing it in a
  // small slot leaves the minification to the compositor, whose bilinear
  // sampling without mipmaps skips texels past 2x: on a 1x display a hand
  // card shrinks it ~4x and the frame text turns soft and jagged. Repaint at
  // the canvas's untransformed size in device pixels instead, which is also
  // the size a hovered hand card grows to.
  const source = result?.canvas;
  useLayoutEffect(() => {
    const target = canvas.current;
    if (!target || !source) return;
    let paintedWidth;
    const repaint = () => { paintedWidth = paintDisplayCanvas(target,source,paintedWidth); };
    repaint();
    const observer = new ResizeObserver(repaint);
    observer.observe(target);
    let media;
    const watchRatio = () => {
      media?.removeEventListener('change',onRatio);
      media = window.matchMedia(`(resolution: ${window.devicePixelRatio || 1}dppx)`);
      media.addEventListener('change',onRatio);
    };
    function onRatio() {watchRatio(); repaint();}
    watchRatio();
    return () => {observer.disconnect(); media?.removeEventListener('change',onRatio);};
  }, [source]);
  const presentation = inspector ? cardPresentation(shown.card) : null;
  const [{cardFinishEffects}] = useBattlefieldAppearance();
  const [liveCanvas,live] = useCardGlintLive(shown.face,presentation,{enabled:Boolean(presentation)&&cardFinishEffects});
  const foil = live.mode === 'live' && live.current;
  const onPointerMove = event => {
    const box = event.currentTarget.getBoundingClientRect();
    live.pointer({x:(event.clientX-box.left)/box.width,y:(event.clientY-box.top)/box.height});
  };
  const regions = useMemo(() => result?.rulesOmitted?[]:cardGlintRegions(result,rulesView), [result,rulesView]);
  // Help targets resolve against the painted rules text itself.
  const helperView = useMemo(() => keywordHelpers && !rulesView && !result?.rulesOmitted
    ? {lines:String(result?.face.rulesText||'').split('\n').filter(line=>line.trim()),actions:new Map()} : null,
  [keywordHelpers,rulesView,result]);
  const paintedFontSize=useMemo(()=>allowScroll&&!result?.rulesOmitted?cardGlintRulesFontSize(result):null,[result,allowScroll]);
  const readable=!allowScroll || paintedFontSize==null || displayWidth==null || paintedFontSize*displayWidth/488>=12;
  const covered=cardGlintActionsCovered(regions,rulesView);
  const kind=result?.api.faceFrame(result.face);
  const overlayRules=Boolean(result&&rulesView&&(result.rulesOmitted||!readable||!covered)&&!result.face.faces?.length
    && ['normal','planeswalker','planeswalker-large','saga'].includes(kind));
  const ready = Boolean(result && (overlayRules || !result.rulesOmitted && readable && covered));
  return <>
    <FrameFallback result={ready?result:null} name={face.name} dealing={dealing && !error && !result} animate={!overlayRules && !allowScroll && !stackKey && !foil}>
      {fallback(face)}
    </FrameFallback>
    <div className="card-glint-surface" style={{display:ready?'block':'none'}}
      onPointerMove={presentation ? onPointerMove : undefined} onPointerLeave={presentation ? () => live.pointer(null) : undefined}>
      <canvas ref={canvas} data-card-glint-colors={stackKey ? liveColors.join('') || 'C' : undefined}
        data-card-glint-frame={updating?'updating':ready?'ready':result?'unavailable':error?'error':'pending'}
        data-card-glint-error={error?.message}
        aria-label={(shown.face.faces ?? [shown.face]).map(part=>`${part.name}: ${part.typeLine}. ${part.rulesText}`).join(' // ')} role="img"/>
      {changingColor && <span className="card-glint-pending-colors">
        {(liveColors.length ? liveColors : ['C']).map(color=><span key={color} data-color={color}>{color}</span>)}
      </span>}
      {presentation && <canvas ref={liveCanvas} className="card-glint-surface__live" aria-hidden="true"
        data-card-glint-finish={foil?presentation.finish:undefined} style={{visibility:foil&&!overlayRules?undefined:'hidden'}}/>}
      {ready && overlayRules && <CardGlintScrollableRules allowScroll={allowScroll} result={result} rulesView={rulesView}
        onActivate={onActivate} highlighted={highlighted} name={face.name}/>}
      {ready && rulesView && !overlayRules && <CardGlintInteractions result={result} regions={regions} rulesView={rulesView}
        onActivate={onActivate} highlighted={highlighted} name={face.name}/>}
      {ready && helperView && <div className="mse-card-interactions"><CardGlintRuleHelpers result={result} rulesView={helperView} name={face.name}/></div>}
      {details && <span className="mse-card-live-details">{details}</span>}
    </div>
  </>;
}
