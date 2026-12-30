import {peekCardGlintImages} from './session.mjs';

const normalize = value => String(value).normalize('NFKD').replace(/\p{M}/gu,'').toLowerCase().replace(/[^\p{L}\p{N}]/gu,'');

export function cardGlintRegions(result, rulesView) {
  if (!result || !rulesView) return [];
  const {api,face,canvas} = result;
  // Only use the painter's own measured layout. Unknown special layouts retain
  // the accessible DOM fallback when their available actions cannot be mapped.
  if (face.faces?.length) return matchedRegions(paintedChars(result),rulesView,{wholeLines:true});
  if (face.frameTemplate || api.hasExtraRules(face) || face.layout === 'prepare') return [];
  const context = canvas.getContext('2d');
  context.save(); context.resetTransform();
  try {
    let layouts;
    const kind = api.faceFrame(face);
    if (kind.startsWith('planeswalker')) layouts = api.planeswalkerRuleRows(context,face).map(row => row.layout);
    else if (kind === 'saga') {
      const saga = api.sagaRuleLayout(context,face);
      layouts = [saga.reminder,...saga.rows.map(row => row.layout)];
    }
    else if (kind === 'normal') layouts = [api.isRetro(face) ? api.retroTextLayout(context,face) : api.ordinaryTextLayout(context,face)];
    else return [];
    return measuredRegions(layouts.filter(Boolean),context,api.rulesFont,rulesView,{saga:kind === 'saga'});
  } finally {context.restore();}
}

// Two-part frames scale, offset and turn their panels, and the painter does not
// expose those layouts. Replay it on a private canvas and note where each rules
// glyph and mana symbol lands, in the coordinates of the whole card.
const painted = new WeakMap();
function paintedChars(result) {
  if (!painted.has(result)) {
    const images = peekCardGlintImages(result);
    // Evicted layers are not an answer; measure again once they are back.
    if (!images) return [];
    painted.set(result,recordChars(result,images));
  }
  return painted.get(result);
}

function recordChars({api,face},images) {
  const canvas = document.createElement('canvas');
  canvas.width = 488; canvas.height = 680;
  const context = canvas.getContext('2d'), chars = [];
  const symbols = new Map();
  for (const part of face.faces) for (const [,symbol] of String(part.rulesText ?? '').matchAll(/\{([^{}]+)\}/g)) {
    for (const image of [images.get(api.manaSymbolAsset(symbol)),images.manaGlyphs?.get(symbol)?.image,images.manaNumerals?.get(symbol)?.image])
      if (image) symbols.set(image,symbol);
  }
  let line = null, lineId = 0;
  const record = (letters,left,top,width,height) => {
    const m = context.getTransform(), at = (x,y) => [m.a*x+m.c*y+m.e,m.b*x+m.d*y+m.f];
    const corners = [at(left,top),at(left+width,top),at(left,top+height),at(left+width,top+height)];
    const xs = corners.map(point => point[0]), ys = corners.map(point => point[1]);
    const box = {left:Math.min(...xs),top:Math.min(...ys)};
    box.width = Math.max(...xs)-box.left; box.height = Math.max(...ys)-box.top;
    // A line continues while the next box is level with it, along the turned axis.
    const turned = Math.abs(m.b) > Math.abs(m.a);
    const center = turned ? box.left+box.width/2 : box.top+box.height/2, size = turned ? box.width : box.height;
    if (!line || line.turned !== turned || Math.abs(line.center-center) > Math.max(line.size,size)*.45) {
      line = {turned,center,size}; lineId++;
    }
    for (const letter of letters) chars.push({letter,lineId,...box});
  };
  const fillText = (text,x,y) => {
    // Titles, types and stats use other typefaces.
    if (!/MPlantin/i.test(context.font)) return;
    const metrics = context.measureText(text);
    const start = context.textAlign === 'center' ? x-metrics.width/2 : x;
    let prefix = '';
    for (const char of text) {
      const left = context.measureText(prefix).width;
      prefix += char;
      const letters = normalize(char);
      if (letters) record(letters,start+left,y-metrics.fontBoundingBoxAscent,context.measureText(prefix).width-left,
        metrics.fontBoundingBoxAscent+metrics.fontBoundingBoxDescent);
    }
  };
  context.fillText = fillText;
  context.strokeText = () => {};
  context.drawImage = (image,...args) => {
    const symbol = symbols.get(image);
    if (symbol) record(normalize(symbol),...args.slice(-4));
  };
  api.paintAssembledFace(context,face,images);
  return chars;
}

export function measuredRegions(layouts, context, rulesFont, rulesView, {saga=false} = {}) {
  const chars = [];
  let lineId = 0;
  for (const layout of layouts) for (const line of layout.lines) {
    lineId++;
    if (line.role !== 'rules') continue;
    let x = line.x ?? layout.x;
    for (const run of line.runs) {
      context.font = rulesFont(run.size,run.italic);
      const letters = [...run.text];
      let prefix = '';
      for (const char of letters) {
        const start = run.symbol ? 0 : context.measureText(prefix).width;
        prefix += char;
        const end = run.symbol ? run.width : context.measureText(prefix).width;
        for (const letter of normalize(char)) chars.push({letter,lineId,left:x+start,top:line.baseline-run.ascent,
          width:end-start,height:run.ascent+run.descent});
      }
      x += run.width;
    }
  }
  return matchedRegions(chars,rulesView,{saga});
}

// `wholeLines` only accepts a rule that starts and ends its own printed lines,
// so the other part of a two-part card cannot claim it by containing its words.
export function matchedRegions(chars, rulesView, {saga=false,wholeLines=false} = {}) {
  const text = chars.map(char => char.letter).join(''), regions = [];
  const claimed = new Set();
  const indexOf = (needle,from) => {
    // Parts are not painted in the order of the rules, and may repeat a line.
    let at = text.indexOf(needle,wholeLines ? 0 : from);
    if (wholeLines) while (at >= 0 && (claimed.has(at) || chars[at-1]?.lineId === chars[at].lineId
      || chars[at+needle.length]?.lineId === chars[at+needle.length-1].lineId)) at = text.indexOf(needle,at+1);
    return at;
  };
  let cursor = 0;
  rulesView.lines.forEach((line,lineIndex) => {
    // Saga chapter badges are painted separately; unbadged granted abilities
    // are drawn before chapters even when they follow them in the live text.
    const chapterPrefix = saga ? line.match(/^\s*[IVXLCDM]+(?:\s*,\s*[IVXLCDM]+)*\s*[—–-]\s*/)?.[0] || '' : '';
    const body = line.slice(chapterPrefix.length);
    const omitted = normalize(chapterPrefix).length;
    let needle = normalize(body), offset = needle ? indexOf(needle,cursor) : -1;
    if (offset < 0 && saga && needle) offset = text.indexOf(needle);
    if (offset < 0) {needle = normalize(body.replace(/^\s*[+−-]?(?:\d+|X)\s*:\s*/i,'')); offset = needle ? indexOf(needle,cursor) : -1;}
    if (offset < 0) return;
    cursor = offset + needle.length;
    claimed.add(offset);
    const group = rulesView.manaGroups?.get(lineIndex), targets = [];
    if (rulesView.ranges) {
      for (const range of rulesView.ranges.get(lineIndex) || []) targets.push({start:offset+Math.max(0,normalize(line.slice(0,range.start)).length-omitted),
        length:normalize(line.slice(range.start,range.end)).length,helper:range.helper,actions:[]});
    } else if (group) {
      let prefix = group.prefix;
      for (const part of group.parts) {
        if (part.type === 'element') targets.push({start:offset+normalize(prefix).length,length:normalize(part.value).length,
          option:part.value,actions:group.options.find(option => option.output === part.value)?.actions || []});
        prefix += part.value;
      }
    } else targets.push({start:offset,length:needle.length,actions:rulesView.actions.get(lineIndex) || []});
    for (const target of targets) {
      const byLine = new Map();
      for (const char of chars.slice(target.start,target.start+target.length)) {
        const region = byLine.get(char.lineId);
        if (region) {
          const right = Math.max(region.left+region.width,char.left+char.width), bottom = Math.max(region.top+region.height,char.top+char.height);
          region.left = Math.min(region.left,char.left); region.top = Math.min(region.top,char.top);
          region.width = right-region.left; region.height = bottom-region.top;
        } else byLine.set(char.lineId,{...char});
      }
      for (const region of byLine.values()) regions.push({...region,lineIndex,actions:target.actions,option:target.option,helper:target.helper,angle:0,...(wholeLines ? {fitted:true} : {})});
    }
  });
  return regions;
}

export function cardGlintActionsCovered(regions,rulesView) {
  if (!rulesView) return true;
  return [...rulesView.actions].every(([lineIndex,actions]) => !actions.length ||
    (rulesView.manaGroups?.has(lineIndex)
      ? rulesView.manaGroups.get(lineIndex).options.every(option => !option.actions.length || regions.some(r => r.lineIndex===lineIndex && r.option===option.output))
      : regions.some(r => r.lineIndex===lineIndex)));
}

// Font sizes in the painter's 488px coordinate space. Only granted abilities
// can switch the inspector to scrolling when the extra text gets too small.
export function cardGlintRulesFontSize(result) {
  if (!result || result.face.faces?.length) return null;
  const {api,face,canvas}=result,context=canvas.getContext('2d');
  context.save();context.resetTransform();
  try {
    const kind=api.faceFrame(face);
    const layouts=kind.startsWith('planeswalker')?api.planeswalkerRuleRows(context,face).map(row=>row.layout)
      :kind==='saga'?(()=>{const saga=api.sagaRuleLayout(context,face);return [saga.reminder,...saga.rows.map(row=>row.layout)];})()
      :kind==='normal'?[api.isRetro(face)?api.retroTextLayout(context,face):api.ordinaryTextLayout(context,face)]:[];
    const sizes=layouts.filter(Boolean).flatMap(layout=>layout.lines.filter(line=>line.role==='rules')
      .flatMap(line=>line.runs.filter(run=>!run.symbol&&run.text.trim()).map(run=>run.size)));
    return sizes.length?Math.min(...sizes):null;
  } finally {context.restore();}
}
