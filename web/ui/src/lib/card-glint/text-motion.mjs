import {peekCardGlintImages} from './session.mjs';

const WIDTH=488, HEIGHT=680;
const RULES_END=180, PAPER_END=240, DIVIDER_START=140, FLAVOR_END=320;

// Ranges are in viewport coordinates. Recover the card's own axes even
// while a hand card is fanned out, scaled, or growing into a preview.
function cardCoordinates(root) {
  const probes=[[0,0],[100,0],[0,100]].map(([x,y])=>{
    const point=document.createElement('i');
    point.style.cssText=`position:absolute;width:0;height:0;left:${x}%;top:${y}%`;
    root.append(point);
    return point;
  });
  const [origin,right,bottom]=probes.map(node=>node.getBoundingClientRect());
  probes.forEach(node=>node.remove());
  const a=(right.x-origin.x)/WIDTH,b=(right.y-origin.y)/WIDTH;
  const c=(bottom.x-origin.x)/HEIGHT,d=(bottom.y-origin.y)/HEIGHT;
  const determinant=a*d-b*c, size=Math.abs(a*d)-Math.abs(b*c);
  if(size<.0001)return null;
  return rect=>{
    const x=rect.x+rect.width/2-origin.x,y=rect.y+rect.height/2-origin.y;
    const width=(Math.abs(d)*rect.width-Math.abs(c)*rect.height)/size;
    const height=(Math.abs(a)*rect.height-Math.abs(b)*rect.width)/size;
    return {x:(d*x-c*y)/determinant-width/2,y:(a*y-b*x)/determinant-height/2,width,height};
  };
}

// Index visible characters in reading order, independent of inline helpers,
// reminder styling, and line wrapping. Repeated words keep their identity.
function sourceRules(box,local) {
  const chars=[];
  const walker=document.createTreeWalker(box,NodeFilter.SHOW_TEXT|NodeFilter.SHOW_ELEMENT);
  for(let node=walker.nextNode();node;node=walker.nextNode()){
    if(node.nodeType===Node.ELEMENT_NODE){
      if(node.dataset.manaSymbol)chars.push({node,symbol:node.dataset.manaSymbol});
    }else if(!node.parentElement.closest('[data-mana-symbol], .sr-only, svg')){
      for(const match of node.data.matchAll(/\S/gu))chars.push({node,index:match.index,text:match[0]});
    }
  }
  let cursor=0;
  const range=document.createRange();
  function locate(node,rect){
    const element=node.nodeType===Node.ELEMENT_NODE?node:node.parentElement;
    return {...local(rect),paragraph:element.closest('p')};
  }
  return {
    take(text,symbol){
      const start=chars[cursor];
      if(!start)return null;
      if(symbol){
        if(start.symbol!==text)return null;
        cursor++;
        return locate(start.node,start.node.getBoundingClientRect());
      }
      for(const letter of text){
        if(chars[cursor]?.text?.toLowerCase()!==letter.toLowerCase())return null;
        cursor++;
      }
      const end=chars[cursor-1];
      range.setStart(start.node,start.index);
      range.setEnd(end.node,end.index+end.text.length);
      return locate(start.node,range.getBoundingClientRect());
    },
    get done(){return cursor===chars.length;},
  };
}

function bounds(words,key){
  const boxes=words.map(word=>word[key]);
  const x=Math.min(...boxes.map(r=>r.x)),y=Math.min(...boxes.map(r=>r.y));
  return {x,y,width:Math.max(...boxes.map(r=>r.x+r.width))-x,height:Math.max(...boxes.map(r=>r.y+r.height))-y};
}

// All ink in a paragraph shares one transform. If a line really must wrap,
// change the break once, like browser reflow, instead of sending words
// diagonally across the text box. Only lines between common breaks rewrap.
function textBlock(words,rewrap){
  const from=bounds(words,'from'),to=bounds(words,'to');
  // A differently wrapped paragraph can have the same outer width at two
  // different type sizes. Match glyph size at the break instead of stretching
  // both arrangements across the entire width.
  const total=(key,axis)=>words.reduce((sum,word)=>sum+word[key][axis],0);
  const ratio=axis=>total('to',axis)/total('from',axis);
  const resize=rewrap && {width:ratio('width'),height:ratio('height')};
  function scale(axis,progress,rect){
    if(!rewrap)return 1/to[axis];
    const ratio=resize[axis];
    const factor=progress<.5
      ?mix(1,Math.min(1,ratio),progress*2)
      :mix(Math.min(1,1/ratio),1,progress*2-1);
    // Stay within the interpolated block even if the line count changes.
    return Math.min(1/rect[axis],factor/mix(from[axis],to[axis],progress));
  }
  return {from,to,paint(out,progress){
    const key=rewrap && progress<.5?'from':'to';
    const rect=key==='from'?from:to;
    out.scale(scale('width',progress,rect),scale('height',progress,rect));
    for(const word of words){
      const {x,y,width,height}=word[key];
      out.save();
      out.translate(x-rect.x,y-rect.y);
      out.scale(width,height);
      word.paint(out);
      out.restore();
    }
  }};
}

function paragraphBlocks(words){
  const center=r=>r.y+r.height/2;
  const newLine=(a,b)=>Math.abs(center(a)-center(b))>Math.max(a.height,b.height)*.55;
  const breaks=[0];
  const changed=new Set();
  for(let i=1;i<words.length;i++){
    const a=words[i-1],b=words[i];
    const before=newLine(a.from,b.from),after=newLine(a.to,b.to);
    if(before && after)breaks.push(i);
    else if(before!==after)changed.add(breaks.at(-1));
  }
  if(!changed.size)return [textBlock(words,false)];
  return breaks.map((start,i)=>textBlock(words.slice(start,breaks[i+1]),changed.has(start)));
}

// Ask the painter itself for the fitted fonts, baselines and horizontal
// scaling. Only this private canvas intercepts text. Cached faces and the
// real interactive canvas are never modified.
function prepareMotion(root,result,images,local) {
  const {api,face,canvas}=result;
  const paper=document.createElement('canvas');
  paper.width=canvas.width;paper.height=canvas.height;
  const ctx=paper.getContext('2d');
  const sx=paper.width/WIDTH,sy=paper.height/HEIGHT;
  ctx.scale(sx,sy);
  const pieces=[];
  const addText=(text,x,y,maxWidth,from)=>{
    const m=ctx.getTransform(),metrics=ctx.measureText(text);
    const width=Math.min(metrics.width,maxWidth??Infinity);
    const ascent=metrics.fontBoundingBoxAscent,height=ascent+metrics.fontBoundingBoxDescent;
    const left=ctx.textAlign==='center'?x-width/2:x;
    const to={x:(m.a*left+m.e)/sx,y:(m.d*(y-ascent)+m.f)/sy,width:m.a*width/sx,height:m.d*height/sy};
    const {font,fillStyle,letterSpacing,textRendering}=ctx;
    pieces.push({from,to,paint(out){
      out.font=font;out.fillStyle=fillStyle;out.letterSpacing=letterSpacing;out.textRendering=textRendering;
      out.scale(1/metrics.width,1/height);
      out.fillText(text,0,ascent);
    }});
  };
  const labels=['.simple-card-frame__heading strong','.simple-card-frame__type [data-fit-label]','.simple-card-frame__footer strong span'];
  const movingLabels=new Set();
  const rects=api.faceRects(face);
  const nativeText=ctx.fillText.bind(ctx);
  ctx.fillText=(text,x,y,maxWidth)=>{
    const m=ctx.getTransform(),baseline=(y*m.d+m.f)/sy;
    const index=['title','type','stats'].findIndex(key=>{
      const [,top,,height]=rects[key];
      return baseline>=top*HEIGHT && baseline<=(top+height)*HEIGHT;
    });
    const node=index>=0 && root.querySelector(labels[index]);
    if(!node||!text||(index===2&&text!==node.textContent))return nativeText(text,x,y,maxWidth);
    movingLabels.add(node);
    const range=document.createRange();range.selectNodeContents(node);
    addText(text,x,y,maxWidth,local(range.getBoundingClientRect()));
  };
  // A basic land's large mana glyph belongs to the paper. Clearing the
  // printed reminder here would change CardGlint's choice of layout.
  api.paintAssembledFace(ctx,result.largeLandSymbol?face:{...face,rulesText:'',rulesParagraphs:[]},images);

  const firstWord=pieces.length;
  const box=root.querySelector('.simple-card-frame__rules');
  const source=sourceRules(box,local);
  if(result.largeLandSymbol || (face.land && source.done && !face.rulesParagraphs?.length)){
    // Some retro frames bake even the labels into the plate. Fade in the
    // actual finished face when there is no shared ink to move.
    return {paper:pieces.length?paper:canvas,pieces,movingLabels,duration:PAPER_END,
      keepReminder:result.largeLandSymbol};
  }
  const layout=api.isRetro(face)?api.retroTextLayout(ctx,face):api.ordinaryTextLayout(ctx,face);
  if(!layout)return null;
  const hasFlavor=!!box.querySelector('.simple-card-frame__flavor');
  let matched=true;
  ctx.fillText=(text,x,y)=>{
    for(const word of text.matchAll(/\S+/gu)){
      const from=source.take(word[0]);
      if(!from){matched=false;return;}
      const offset=ctx.measureText(text.slice(0,word.index)).width;
      addText(word[0],x+offset,y,undefined,from);
    }
  };
  const symbol=(context,text,x,y,size)=>{
    const from=source.take(text,true);
    if(!from){matched=false;return;}
    const m=context.getTransform();
    const to={x:(m.a*x+m.e)/sx,y:(m.d*y+m.f)/sy,width:size*m.a/sx,height:size*m.d/sy};
    pieces.push({from,to,paint(out){
      out.drawImage(canvas,to.x*sx,to.y*sy,to.width*sx,to.height*sy,0,0,1,1);
    }});
  };
  // Keep the layout computed with flavor, including its effect on line breaks.
  // Flavor already present in the fallback moves with the other paragraphs.
  const newFlavor=hasFlavor?[]:layout.lines.filter(line=>line.role==='flavor');
  const shared=hasFlavor?layout.lines:layout.lines.filter(line=>line.role==='rules');
  api.paintRulesLayout(ctx,{...layout,lines:shared,separators:[]},{},symbol);
  if(!matched || !source.done || !pieces.length || pieces.some(({from,to})=>
    !(from.width>0 && from.height>0 && to.width>0 && to.height>0)))return null;
  const paragraphs=new Map();
  for(const word of pieces.splice(firstWord)){
    const {paragraph}=word.from;
    if(!paragraphs.has(paragraph))paragraphs.set(paragraph,[]);
    paragraphs.get(paragraph).push(word);
  }
  for(const words of paragraphs.values())pieces.push(...paragraphBlocks(words));

  const divider={...layout,lines:[]};
  const flavor={...layout,lines:newFlavor,separators:[]};
  function reveal(out,elapsed){
    if(divider.separators.length && elapsed>DIVIDER_START){
      out.save();
      out.globalAlpha=phase(elapsed,DIVIDER_START,PAPER_END);
      api.paintRulesLayout(out,divider,images);
      out.restore();
    }
    if(newFlavor.length && elapsed>RULES_END){
      const progress=phase(elapsed,RULES_END,FLAVOR_END);
      const top=newFlavor[0].inkBounds[1]-1;
      const [,y,,height]=newFlavor.at(-1).inkBounds;
      out.save();
      out.globalAlpha=progress;
      out.beginPath();
      out.rect(0,top,WIDTH,(y+height+1-top)*progress);
      out.clip();
      api.paintRulesLayout(out,flavor,images);
      out.restore();
    }
  }
  return {paper,pieces,movingLabels,reveal,duration:newFlavor.length?FLAVOR_END:PAPER_END};
}

export function prepareCardTextMotion(root,result){
  const {api,face}=result;
  const background=root.querySelector('[data-frame-mode=baked]');
  if(!background || api.faceFrame(face)!=='normal'
    || face.faces?.length || face.frameTemplate || api.hasExtraRules(face))return null;
  const images=peekCardGlintImages(result);
  if(!images)return null;
  const local=cardCoordinates(root);
  if(!local)return null;
  const motion=prepareMotion(root,result,images,local);
  const host=root.parentElement;
  return motion?onFinish=>playMotion(host,background,motion,onFinish):null;
}

const mix=(a,b,t)=>a+(b-a)*t;
function phase(elapsed,start,end){
  const t=Math.max(0,Math.min(1,(elapsed-start)/(end-start)));
  return t*t*(3-2*t);
}

function playMotion(host,background,{paper,pieces,movingLabels,reveal,duration,keepReminder},onFinish){
  // React has detached the fallback. Keep just its paper and already loaded
  // art behind the translucent new frame, without any duplicate rules ink.
  background.classList.add('card-frame-old-paper');
  background.inert=true;
  background.setAttribute('aria-hidden','true');
  // A reminder replaced by a large glyph fades out with the old paper.
  if(!keepReminder)background.querySelector('.simple-card-frame__rules').replaceChildren();
  for(const label of movingLabels)label.replaceChildren();
  const layer=document.createElement('canvas');
  layer.className='card-frame-text-motion';
  layer.setAttribute('aria-hidden','true');
  layer.width=paper.width;layer.height=paper.height;
  const out=layer.getContext('2d');
  let frame;
  const cancel=()=>{cancelAnimationFrame(frame);layer.remove();background.remove();onFinish();};
  const start=performance.now();
  function draw(now){
    const elapsed=now-start;
    if(elapsed>=duration){cancel();return;}
    const progress=phase(elapsed,0,RULES_END);
    // Replace the previous sample so the fade is independent of frame rate.
    // Restore full opacity before drawing any moving words or mana symbols.
    out.save();
    out.globalCompositeOperation='copy';
    out.globalAlpha=phase(elapsed,0,PAPER_END);
    out.drawImage(paper,0,0);
    out.restore();
    out.save();
    out.scale(layer.width/WIDTH,layer.height/HEIGHT);
    for(const {from,to,paint} of pieces){
      out.save();
      out.translate(mix(from.x,to.x,progress),mix(from.y,to.y,progress));
      out.scale(mix(from.width,to.width,progress),mix(from.height,to.height,progress));
      paint(out,progress);
      out.restore();
    }
    reveal?.(out,elapsed);
    out.restore();
    frame=requestAnimationFrame(draw);
  }
  draw(start);
  host.append(background,layer);
  return cancel;
}
