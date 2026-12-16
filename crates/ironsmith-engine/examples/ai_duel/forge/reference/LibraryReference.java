// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.ai.ability.ExploreAi;
import forge.card.*;
import forge.card.mana.ManaCost;
import forge.game.*;
import forge.game.card.*;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class LibraryReference extends Reference {
    public static void main(String[] args) throws Exception {
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.BASIC_TYPES.add("Forest");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var forest=CardRules.fromScript(List.of("Name:Forest","ManaCost:no cost","Types:Basic Land Forest","Oracle:"));
        var land=new PaperCard(forest,"TST",CardRarity.Common);
        try(var out=new PrintWriter(args[1])){
            for(String name:List.of("Default","Cautious","Reckless","Experimental")){
                profile=name;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Library"));
                var p=game.getPlayers().get(0);
                var controller=(PlayerControllerAi)p.getController();
                for(int count:new int[]{0,1,2,3,4,6}) for(int held:new int[]{0,1}){
                    var lands=new ArrayList<Card>();
                    for(int i=0;i<count;i++) lands.add(Card.fromPaperCard(land,p));
                    p.getZone(ZoneType.Battlefield).setCards(lands);
                    p.getZone(ZoneType.Hand).setCards(held==1?List.of(Card.fromPaperCard(land,p)):List.of());
                    for(int cost:new int[]{0,1,2,3,4,5,6,7,8}){
                        var card=fixture(p,false,2,2,"");
                        card.setManaCost(ManaCost.get(cost));
                        p.getZone(ZoneType.Library).setCards(List.of(card));
                        out.printf("explore %s %d %d %d %b%n",name,count,held,cost,ExploreAi.shouldPutInGraveyard(card,p));
                        for(int n:new int[]{4,5,6,8,9,10,11,16}){
                            var library=new ArrayList<Card>(SpellReference.cards(p,n-1));
                            library.add(card);
                            p.getZone(ZoneType.Library).setCards(library);
                            var top=new CardCollection();
                            top.add(card);
                            var pair=controller.arrangeForSurveil(top);
                            out.printf("surveil %s %d %d %d %d %b%n",name,count,held,cost,n,pair.getRight().contains(card));
                        }
                    }
                }
            }
        }
    }
}
