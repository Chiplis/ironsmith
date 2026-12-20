import {requestInspectorDetails} from '@/lib/inspector-details-cache';
import {useEffect,useRef} from 'react';
import {useGame} from '@/context/GameContext';
import {useI18n} from '@/i18n/I18nContext';
import {CardGlintPreparer,cardGlintPreparationCards,prepareCardGlintFace} from '@/lib/card-glint/preparation.mjs';
import {loadCardGlint} from '@/lib/card-glint/session.mjs';
import {loadHandSource} from '@/lib/card-glint/hand.mjs';
import {handManaCostPresentation} from '@/lib/hand-mana-cost';
import {withOfficialOracleText} from '@/lib/hand-oracle-text';
import {isCompiledCardName} from '@/lib/scryfall';

export default function CardGlintZonePreparation(){
  const {state,game}=useGame(), {locale}=useI18n(), preparer=useRef(null);
  const current=useRef({state,game});

  useEffect(()=>{
    // Start the library/font stylesheet while the initial board is loading.
    loadCardGlint().catch(()=>{});
    const value=new CardGlintPreparer({prepare:async card=>{
      const {game,state}=current.current;
      if (card.stackSpell) return prepareCardGlintFace(card,{locale});
      const player=state?.players?.find(player=>String(player.id)===String(state.perspective));
      if (card.oracle_text != null && !card.stackAbility && !isCompiledCardName(card.name)
          && player?.hand_cards?.some(item=>item.id===card.id)) {
        const source=await loadHandSource(card.name).catch(()=>null);
        return prepareCardGlintFace(withOfficialOracleText(handManaCostPresentation(card,state),source),{locale,hand:true});
      }
      return prepareCardGlintFace(card,{locale,resolveDetails:card=>
        game && card.id!=null ? requestInspectorDetails(game,state,card.id) : null});
    }});
    preparer.current=value;
    return ()=>{value.dispose();if(preparer.current===value)preparer.current=null;};
  },[locale,game]);
  useEffect(()=>{
    current.current={state,game};
    preparer.current?.update(cardGlintPreparationCards(state));
  },[state,locale,game]);
  return null;
}
