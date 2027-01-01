import {presentCardGlintFace} from './printing-choices.mjs';

// Where each editable part of a card is painted, as fractions of the whole card:
// [left, top, width, height]. `rotation` is the direction its text reads.
const WIDTH = 488, HEIGHT = 680;
const PARTS = ['title','art','type','rules','stats','footer'];
const scaled = ([x,y,w,h],width = WIDTH,height = HEIGHT) => [x/width,y/height,w/width,h/height];

// The ordinary modern frame, used until the painter has loaded.
export const DEFAULT_EDIT_REGION = Object.freeze({
  rotation:0,
  title:[.083,.051,.829,.054],art:[.076,.112,.847,.442],type:[.083,.564,.829,.054],
  rules:[.076,.625,.847,.262],stats:[.77,.887,.182,.069],footer:[.066,.932,.866,.045],
});

const FOOTER = [.066,.932,.866,.045];

// The painter places an Adventure's inset title and type itself, without rects.
const ADVENTURE_SPELL = {title:scaled([40,434,193,21]),type:scaled([40,463,193,20.1])};

const pick = rects => Object.fromEntries(PARTS.map(part => [part,rects[part]?.[2] > 0 ? rects[part] : null]));
const isUpright = ([,,width,height]) => height*HEIGHT > width*WIDTH;

function flipPanel(panel,turned) {
  const rects = Object.fromEntries(Object.entries(panel).map(([part,[x,y,w,h]]) =>
    [part,scaled(turned ? [375-x-w,523-y-h,w,h] : [x,y,w,h],375,523)]));
  return {...pick(rects),rotation:turned ? 180 : 0};
}

function paintedRegions(api,face,faceIndex) {
  const presented = presentCardGlintFace(api,face);
  const panels = api.splitPanels(presented);
  if (panels.length) return panels.map((panel,index) => {
    const rects = pick(api.faceRects(panel.face));
    const placed = PARTS.map(part => [part,rects[part] && api.panelRect(panel,rects[part])]);
    // Halves have no stat box of their own and share the whole card's footer.
    return {...Object.fromEntries(placed),index,rotation:panel.rotation,stats:null,footer:index ? null : FOOTER};
  });
  const main = {...pick(api.faceRects(presented)),rotation:0};
  if (presented.faces?.length === 2) {
    if (presented.layout === 'flip') return api.FLIP_PANEL_RECTS.map((panel,index) =>
      ({...flipPanel(panel,index === 1),index,art:index ? null : main.art,footer:index ? null : main.footer}));
    if (presented.layout === 'adventure') {
      const {permanent,spell} = api.ADVENTURE_RULE_BOUNDS;
      const rules = box => scaled([box.x,box.y,box.width,box.height]);
      return [{...main,index:0,rules:rules(permanent)},
        {...pick({...ADVENTURE_SPELL,rules:rules(spell)}),index:1,rotation:0}];
    }
    if (presented.layout === 'prepare') return [{...main,index:0},{...pick(api.PREPARE_SPELL_RECTS),index:1,rotation:0}];
  }
  // Battles are printed sideways and read from the bottom of the card up.
  return [{...main,index:faceIndex,rotation:isUpright(main.title) ? -90 : 0}];
}

export function cardEditRegions(api,face,faceIndex = 0) {
  if (api && face) {
    try { return paintedRegions(api,face,faceIndex); }
    catch (error) { console.warn('[card-glint] Editable regions unavailable',error); }
  }
  return [{...DEFAULT_EDIT_REGION,index:faceIndex}];
}

// The mana cost sits at the reading end of the title bar.
export function splitTitle([x,y,w,h],rotation,symbolCount) {
  const upright = Math.abs(rotation) === 90;
  const length = upright ? h*HEIGHT : w*WIDTH;
  const share = Math.min(.5,(symbolCount ? Math.max(56,symbolCount*21+12) : 88)/length);
  if (upright) {
    const cost = h*share;
    return rotation === -90
      ? {name:[x,y+cost,w,h-cost],cost:[x,y,w,cost]}
      : {name:[x,y,w,h-cost],cost:[x,y+h-cost,w,cost]};
  }
  const cost = w*share;
  return rotation === 180
    ? {name:[x+cost,y,w-cost,h],cost:[x,y,cost,h]}
    : {name:[x,y,w-cost,h],cost:[x+w-cost,y,cost,h]};
}

// The set symbol at the reading end of the type bar has its own control.
export function typeRect([x,y,w,h],rotation) {
  const share = .12;
  if (rotation === -90) return [x,y+h*share,w,h*(1-share)];
  if (rotation === 90) return [x,y,w,h*(1-share)];
  return [rotation === 180 ? x+w*share : x,y,w*(1-share),h];
}

// Credits stop short of the stat box; a Battle's run up its right edge.
export function creditsRect([x,y,w,h]) {
  return isUpright([x,y,w,h]) ? [x,y+h*.2,w,h*.8] : [x,y,w*.78,h];
}

// Editing the rules must not cover a stat box printed over their lower edge.
export function rulesEditingRect(rules,stats) {
  const rect = editingRect(rules,.6,.22);
  const covers = stats && stats[1] > rect[1] + .15 && stats[1] < rect[1]+rect[3] && stats[0] < rect[0]+rect[2];
  return covers ? [rect[0],rect[1],rect[2],stats[1]-rect[1]-.006] : rect;
}

// Small or sideways parts open into a comfortable upright box while editing.
export function editingRect([x,y,w,h],minWidth,minHeight) {
  const place = (start,size,wanted) => Math.min(Math.max(.03,start+(size-wanted)/2),.97-wanted);
  const width = Math.max(w,minWidth), height = Math.max(Math.min(h,minHeight*2),minHeight);
  return [place(x,w,width),place(y,h,height),width,height];
}
