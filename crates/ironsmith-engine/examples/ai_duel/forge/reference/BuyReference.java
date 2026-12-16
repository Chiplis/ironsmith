// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.phase.PhaseType;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class BuyReference extends Reference {
    static PaperCard spell(String keyword,int base,int extra){
        var rules=CardRules.fromScript(List.of("Name:Recurrence","ManaCost:"+base,"Types:Sorcery",
            "K:"+keyword+":"+extra,"A:SP$ Draw | Cost$ "+base+" | NumCards$ 1 | SpellDescription$ Draw a card.","Oracle:Draw a card."));
        return new PaperCard(rules,"TST",CardRarity.Common);
    }
    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.BASIC_TYPES.add("Forest");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        try(var out=new PrintWriter(args[1])){
            for(String mode:new String[]{"Default","Reckless","Cautious","Experimental"}){
                profile=mode;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Optional costs"));
                var p=game.getPlayers().get(0);
                var ai=((PlayerControllerAi)p.getController()).getAi();
                p.getZone(ZoneType.Library).setCards(StrategyReference.creatures(p,15));
                game.getPhaseHandler().devModeSet(PhaseType.MAIN2,p,false,8);
                for(int tapped:new int[]{0,2})for(int mana=1;mana<=8;mana++){
                    var field=new ArrayList<Card>();
                    for(int i=0;i<mana;i++)field.add(LandReference.land(p,4));
                    for(int j=0;j<tapped;j++){
                        var land=LandReference.land(p,4);
                        land.setTapped(true);
                        field.add(land);
                    }
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    for(String keyword:new String[]{"Buyback","Kicker"})if(tapped==0 || keyword.equals("Buyback"))for(int base:new int[]{1,2,3})if(base<=mana && (tapped==0 || base==1))
                    for(int extra:new int[]{1,2,3,5})for(int copies:new int[]{1,2}){
                        var def=spell(keyword,base,extra);
                        var card=Card.fromPaperCard(def,p);
                        p.getZone(ZoneType.Hand).setCards(copies==1?List.of(card):List.of(card,Card.fromPaperCard(def,p)));
                        MyRandom.setRandom(new Random(7));
                        var sa=ComputerUtilAbility.getOriginalAndAltCostAbilities(List.of(card.getFirstSpellAbility()),p).get(0);
                        boolean play=ai.canPlaySa(sa)==AiPlayDecision.WillPlay;
                        out.printf("%s %s %d %d %d %d %d %s%n",profile,keyword,tapped,mana,base,extra,copies,!play?"pass":sa.getPayCosts().getTotalMana().getCMC()>base?"pay":"cast");
                    }
                }
            }
        }
    }
}
