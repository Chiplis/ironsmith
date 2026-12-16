import {frameCardForEntry} from '../stack-entry-frame.js';
import {actionAbilityText,inspectorRulesLines} from '../inspector-ability-lines.js';
import {isHiddenCardName,resolveScryfallImageUrl,resolveScryfallLocalizedImageUrl,resolveScryfallPrintingMetadata} from '../scryfall.js';
import {cardFrameSnapshot,cardFrameFaceIndex} from '../card-frame-snapshot.mjs';
import {cardGlintFace} from './card.mjs';
import {renderCardGlint,hasCardGlintFrame} from './session.mjs';
import {warmLocalizedHandFrame} from '../../i18n/handFrameTranslations.js';

// Warm our visible hand first, then battlefields and the remaining public zones.
// Compact cards and closed zone viewers still need full inspection frames.
export function cardGlintZoneCards(state){
  const players=state?.players ?? [], cards=[];
  const add=card=>{if(card?.name && !card.face_down && !card.source_kind && !isHiddenCardName(card.name))cards.push(card);};
  const own=state?.perspective == null ? null : players.find((player,index)=>String(player.id ?? player.index ?? index)===String(state.perspective));
  for(const card of own?.hand_cards ?? [])add(card);
  for(const player of players)for(const card of player.battlefield ?? [])add(card);
  for(const zone of ['command_cards','exile_cards','graveyard_cards'])
    for(const player of players)for(const card of player[zone] ?? [])add(card);
  return cards;
}

// Use the same visible sources and frame construction as the stack. Only
// activated abilities with a priority action are candidates (never mana).
export function cardGlintPreparationCards(state){
  const cards=cardGlintZoneCards(state);
  if(state?.decision?.kind!=='priority')return cards;
  const actions=new Map();
  for(const action of state.decision.actions || []){
    if(action.kind!=='activate_ability' || action.payment_proven===false)continue;
    const id=String(action.object_id ?? action.action_ref?.source);
    if(!actions.has(id))actions.set(id,[]);
    actions.get(id).push({
      index:action.ability_index ?? action.action_ref?.ability_index,
      text:actionAbilityText(action),
    });
  }
  if(!actions.size)return cards;
  return cards.flatMap(card=>[card,...(actions.get(String(card.id)) || []).map(stackAbility=>({...card,stackAbility}))]);
}

function displayedImage(card){
  if(typeof document==='undefined' || card.id==null)return null;
  return [...document.querySelectorAll('[data-object-id][data-card-image-url]')]
    .find(node=>node.dataset.objectId===String(card.id) && !node.classList.contains('stack-card'))?.dataset.cardImageUrl || null;
}
export async function prepareCardGlintFace(card,{locale='en',hand=false,resolveImage,resolveDetails,resolvePrinting=resolveScryfallPrintingMetadata}={}){
  if (resolveDetails) {
    const details = await resolveDetails(card);
    if (details) {
      card = {...card,...details};
      if (Array.isArray(details.compiled_text) || Array.isArray(details.abilities)) {
        card.oracle_text = inspectorRulesLines(details.compiled_text,details.abilities).join('\n');
      }
    }
  }
  if(card.stackAbility){
    const {index,text}=card.stackAbility;
    const line=card.ability_lines?.find(line=>line.kind==='activated' && line.ability_index===index);
    card=frameCardForEntry({ability_kind:'Activated',source_ability_text:line?.text || text},card);
  }
  let imageUrl = null, printing = null;
  try {
    imageUrl = resolveImage ? await resolveImage(card) : displayedImage(card);
    if (!resolveImage && !imageUrl) {
      imageUrl = locale === 'en' ? null : await resolveScryfallLocalizedImageUrl(card.name, locale, 'normal');
      imageUrl ||= await resolveScryfallImageUrl(card.name, 'normal');
    }
  } catch { /* Custom cards and offline lookups still get a default frame. */ }
  try {
    printing = imageUrl ? await resolvePrinting(imageUrl) : null;
  } catch { /* Keep custom art and render with default printing decoration. */ }
  const printable=hand && locale!=='en' ? await warmLocalizedHandFrame(card,locale) : card;
  return cardGlintFace(JSON.parse(cardFrameSnapshot(printable)),{imageUrl,printing,faceIndex:cardFrameFaceIndex(card,imageUrl)});
}

export class CardGlintPreparer {
  constructor({prepare=prepareCardGlintFace,render=renderCardGlint,has=hasCardGlintFrame,
    schedule=callback=>setTimeout(callback,0),concurrency=2}={}){
    Object.assign(this,{prepare,render,has,schedule,concurrency});
    this.desired=new Map(); this.prepared=new Map(); this.running=new Set(); this.queue=[]; this.disposed=false;
  }
  update(cards){
    if(this.disposed)return;
    this.desired=new Map(cards.map(card=>{
      const key=cardFrameSnapshot(card);
      return [card.stackAbility ? key+JSON.stringify(card.stackAbility) : key,card];
    }));
    for(const key of this.prepared.keys())if(!this.desired.has(key))this.prepared.delete(key);
    this.queue=[...this.desired].filter(([key])=>!this.running.has(key) &&
      (!this.prepared.has(key) || !this.has(this.prepared.get(key))));
    this.pump();
  }
  pump(){
    while(!this.disposed && this.running.size<this.concurrency && this.queue.length){
      const [key,card]=this.queue.shift(); this.running.add(key);
      this.schedule(async()=>{
        try{
          if(this.disposed || !this.desired.has(key))return;
          const face=await this.prepare(card);
          if(this.disposed || !this.desired.has(key))return;
          await this.render(face,{background:true});
          if(!this.disposed && this.desired.has(key))this.prepared.set(key,face);
        }catch{/* Keep the visible fallback usable; retry on a later state update. */}
        finally{this.running.delete(key);this.pump();}
      });
    }
  }
  dispose(){this.disposed=true;this.queue=[];this.desired.clear();this.prepared.clear();}
}
