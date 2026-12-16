// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class ShapeReference extends Reference {
    public static void main(String[] args)throws Exception {
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.BASIC_TYPES.add("Forest");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        try(var out=new PrintWriter(args[1])){
            var entries=List.of(registered("A"),registered("B"));
            var rules=new GameRules(GameType.Constructed);
            var game=new Game(entries,rules,new Match(rules,entries,"Shape"));
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            var host=CurveReference.card(p,1);
            var sa=forge.game.ability.AbilityFactory.getAbility("AB$ Discard | Cost$ 2 | Defined$ You | NumCards$ 1 | Mode$ TgtChoose | AILogic$ VolrathsShapeshifter | SpellDescription$ Discard a card.",host);
            sa.setActivatingPlayer(p);
            for(int mana:new int[]{2,3,5,7}){
                var field=new ArrayList<Card>();
                field.add(host);
                for(int i=0;i<mana;i++)field.add(CurveReference.card(p,0));
                p.getZone(ZoneType.Battlefield).setCards(field);
                for(String top:List.of("-","0","1","2","3","4","6")){
                    p.getZone(ZoneType.Graveyard).setCards(IntuitionReference.cards(p,top));
                    // This handler dereferences a null permanent spell with one land and nothing else.
                    for(String pattern:List.of("-","1","3","4","7","15","51","26","62","342","037","331","52")){
                        var hand=IntuitionReference.cards(p,pattern);
                        p.getZone(ZoneType.Hand).setCards(hand);
                        for(var card:hand)if(card.isCreature())card.getSpellPermanent().setActivatingPlayer(p);
                        for(int ph=0;ph<5;ph++){
                            game.getPhaseHandler().devModeSet(new PhaseType[]{PhaseType.MAIN1, PhaseType.COMBAT_BEGIN, PhaseType.MAIN2, PhaseType.COMBAT_BEGIN, PhaseType.END_OF_TURN}[ph],ph<3?p:q,false,8);
                            MyRandom.setRandom(new Random(7));
                            var answer=SpecialCardAi.VolrathsShapeshifter.consider(p,sa);
                            int index=-1;
                            if(answer.willingToPlay()){
                                var chosen=SpecialCardAi.VolrathsShapeshifter.targetBestCreature(p,sa);
                                index=hand.indexOf(chosen.getFirst());
                                if(index<0)throw new AssertionError(pattern);
                            }
                            out.printf("%d %s %s %d %d%n",mana,top,pattern,ph,index);
                        }
                    }
                }
            }
        }
    }
}
