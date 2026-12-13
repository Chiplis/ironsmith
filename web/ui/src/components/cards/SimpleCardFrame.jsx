import useCardRulesFit from './useCardRulesFit';
import {ManaCostIcons,SymbolText} from '@/lib/mana-symbols';
import {cardFrameTone} from '@/lib/card-frame-tone';
import {cardArtCropUrl} from '@/lib/card-image-variants';
import {cardFrameRules} from '@/lib/card-frame-snapshot.mjs';
import LoadingCardArt from './LoadingCardArt';
import {cardArtColors,normalizeArtColors} from '@/lib/card-art-colors';
import useUiText from '@/i18n/useUiText';
import {rulesSourceFrame} from '@/lib/rules-source-frame';
import {splitLoyaltyAbility} from '@/lib/loyalty-ability';
import '@/styles/card-typography.css';
import './card-frame-presentation.css';

// Shipped stock frames need no renderer; rules-source cards keep their CSS frame.
export default function SimpleCardFrame({card,imageUrl,faceIndex=0,rulesContent,allowScroll=false,details,baked=false,glintFace}) {
  const ui=useUiText();
  const faces=card.card_faces?.length?card.card_faces:[card];
  const multipart=['split','aftermath','adventure','prepare','room','flip'].includes(card.layout);
  const face=faces[faceIndex]??faces[0];
  const shown=multipart?faces:[face];
  const type=glintFace?.typeLine || face.type_line_display || face.type_line || card.type_line_display || card.type_line;
  const art=glintFace?.illustration || cardArtCropUrl(imageUrl);
  const sourceFrame=rulesSourceFrame(card);
  const planeswalker=!multipart && (/\bPlaneswalker\b/i.test(type||'')
    || cardFrameRules(face).split('\n').some(line=>splitLoyaltyAbility(line)));
  const colors=glintFace ? normalizeArtColors(glintFace.currentColors ?? glintFace.colors) : cardArtColors(face);
  const land=glintFace?.land ?? /\bLand\b/i.test(type||'');
  const artifact=glintFace?.artifact ?? /\bArtifact\b/i.test(type||'');
  const frameColors=normalizeArtColors(glintFace?.frameColors ?? colors);
  const tone=cardFrameTone({cards:glintFace?[{colors:frameColors}]:[face,card],manaCost:face.mana_cost??card.mana_cost,typeLine:type});
  const frameKey=land?'land':artifact?'C':frameColors.join('')||'colorless';
  // Ordinary stock plates reserve most of the face for art. Loyalty abilities
  // need the taller rules area of a planeswalker, including in the fallback.
  const stock=baked&&!sourceFrame&&!planeswalker;
  const cost=face.display_mana_cost??card.display_mana_cost??face.mana_cost??card.mana_cost;
  const symbol=stock && glintFace?.printingSymbol?.url;
  const set=glintFace?.collectorSetCode || glintFace?.setCode;
  const credit=stock && !details && (set || glintFace?.artist || glintFace?.collectorNumber);
  const textKey=shown.map(value=>cardFrameRules(value)+'\n'+(value.flavor_text??'')).join('\n');
  const density=textKey.length>340?'dense':textKey.length>140 || textKey.split('\n').length>5?'long':'normal';
  const stats=face.power!=null&&face.toughness!=null?`${face.power}/${face.toughness}`
    :face.power_toughness??face.defense??face.loyalty;
  const rules=useCardRulesFit([textKey,type,face.name,cost,symbol,stats].join('\n'),{allowScroll,fitLabels:stock});
  return <article className="simple-card-frame" data-frame-mode={stock?"baked":"simple"} data-card-frame-tone={tone.tone}
    data-stock={stock?frameKey:undefined}
    data-frame-layout={planeswalker?'planeswalker':undefined}
    data-interactive-rules={rulesContent ? "true" : undefined}
    data-rules-source={sourceFrame ? card.source_kind : undefined}
    style={{...tone.style,...(sourceFrame ? {'--rules-source-color':sourceFrame.color} : {})}} aria-label={face.name||card.name||ui('Card details')}>
    {stock&&<img className="simple-card-frame__stock" src={`${import.meta.env.BASE_URL}card-frames/default/${frameKey}.webp`} alt=""/>}
    <header className="simple-card-frame__heading"><strong data-fit-label="">{face.name||card.name}</strong>
      <ManaCostIcons cost={cost} size="1em" /></header>
    <div className="simple-card-frame__art">
      {sourceFrame&&<div className="rules-source-emblem" aria-hidden="true"><span>{sourceFrame.symbol}</span><strong>{sourceFrame.label}</strong></div>}
      {(art||!sourceFrame)&&<LoadingCardArt src={art} pending={!imageUrl} colors={colors} variant="hand" reveal={!baked} alt="" decoding="async" referrerPolicy="no-referrer"/>}
    </div>
    <div className="simple-card-frame__type"><span data-fit-label="">{type||ui('Card')}</span>
      {symbol && <span className="simple-card-frame__set" data-rarity={glintFace.rarity}
        style={{maskImage:`url("${symbol}")`}}/>}</div>
    <div className="simple-card-frame__rules" ref={rules} data-scroll={allowScroll} data-density={density} data-has-stats={stats!=null}>
      {rulesContent?<>{rulesContent}{face.flavor_text&&<p className="simple-card-frame__flavor">{face.flavor_text}</p>}</>:shown.map((part,index)=><section key={index}>
        {index>0&&<><header className="simple-card-frame__heading"><strong>{part.name}</strong><ManaCostIcons cost={part.display_mana_cost??part.mana_cost} size="1em"/></header>
          <div className="simple-card-frame__type">{part.type_line_display??part.type_line}</div></>}
        {cardFrameRules(part).split('\n').filter(Boolean).map((line,i)=><p key={i}><SymbolText rulesText symbolSize="1em" text={line}/></p>)}
        {part.flavor_text&&<p className="simple-card-frame__flavor">{part.flavor_text}</p>}
      </section>)}
    </div>
    <footer className="simple-card-frame__footer">
      {details&&<span className="card-frame-live-details">{details}</span>}
      {credit&&<span className="simple-card-frame__credit">
        {glintFace.collectorNumber} {glintFace.rarity?.[0]}<br/>{set} {glintFace.artist}
      </span>}
      {stock&&glintFace?.securityStamp==='oval'&&<span className="simple-card-frame__stamp"/>}
      {stats!=null&&<strong><span>{stats}</span></strong>}
    </footer>
  </article>;
}
