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

public class SurvivalReference extends Reference {
    public static void main(String[] args)throws Exception {
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.BASIC_TYPES.add("Forest");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        try(var out=new PrintWriter(args[1])){
            var entries=List.of(registered("A"),registered("B"));
            var rules=new GameRules(GameType.Constructed);
            var game=new Game(entries,rules,new Match(rules,entries,"Survival"));
            var p=game.getPlayers().get(0);
            game.getPhaseHandler().devModeSet(PhaseType.END_OF_TURN,game.getPlayers().get(1),false,8);
            for(String hand:List.of("1","2","13","31","16","52","17","64","53","0","01","063","R37","R5","R062"))
            for(String library:List.of("2","3","6","14","421","36","75","R2R1R","147","-"))
            for(int mana=1;mana<=7;mana++){
                var held=IntuitionReference.cards(p,hand);
                var pile=IntuitionReference.cards(p,library);
                var lands=new ArrayList<Card>();
                for(int i=0;i<mana;i++)lands.add(CurveReference.card(p,0));
                p.getZone(ZoneType.Battlefield).setCards(lands);
                p.getZone(ZoneType.Hand).setCards(held);
                p.getZone(ZoneType.Library).setCards(pile);
                MyRandom.setRandom(new Random(7));
                var discard=SpecialCardAi.SurvivalOfTheFittest.considerDiscardTarget(p);
                int index=held.indexOf(discard);
                int chosen=-1;
                if(index>=0){
                    lands.get(0).setTapped(true);
                    var after=new ArrayList<>(held);
                    after.remove(discard);
                    p.getZone(ZoneType.Hand).setCards(after);
                    var chosenCard=SpecialCardAi.SurvivalOfTheFittest.considerCardToGet(p,null);
                    chosen=pile.indexOf(chosenCard);
                }
                out.printf("%s %s %d %d %d%n",hand,library,mana,index,chosen);
            }
        }
    }
}
