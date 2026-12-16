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

public class ScrollReference extends Reference {
    public static void main(String[] args)throws Exception {
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var entries=List.of(registered("A"),registered("B"),registered("C"));
        var rules=new GameRules(GameType.Constructed);
        var game=new Game(entries,rules,new Match(rules,entries,"Threshold"));
        var p=game.getPlayers().get(0);
        var q=game.getPlayers().get(1);
        var r=game.getPlayers().get(2);
        game.getPhaseHandler().devModeSet(PhaseType.MAIN2,p,false,5);
        try(var out=new PrintWriter(args[1])){
            for(int count=0;count<=5;count++){
                for(int state=0;state<Math.pow(3,count);state++){
                    var hand=new ArrayList<Card>();
                    int cursor=state;
                    for(int i=0;i<count;i++){
                        hand.add(SearchReference.creature(p,new String[]{"Grizzly Bears","Llanowar Elves","Serra Angel"}[cursor%3],2,false));
                        cursor/=3;
                    }
                    p.getZone(ZoneType.Hand).setCards(hand);
                    out.printf("%d %d %b %s%n",count,state,SpecialCardAi.CursedScroll.consider(p,null),
                        hand.isEmpty()?"-":SpecialCardAi.CursedScroll.chooseCard(p,null));
                }
            }
        }
    }
}
