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

public class GateReference extends Reference {
    static Card gate(forge.game.player.Player p,int i){
        var rules=CardRules.fromScript(List.of("Name:Gate"+i,"ManaCost:no cost","Types:Land Gate","Oracle:"));
        return Card.fromPaperCard(new PaperCard(rules,"TST",CardRarity.Common),p);
    }
    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.LAND_TYPES.add("Gate");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        try(var out=new PrintWriter(args[1])){
            for(int players:new int[]{2,3}){
                var entries=players==2?List.of(registered("A"),registered("B")):List.of(registered("A"),registered("B"),registered("C"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Gate"));
                var p=game.getPlayers().get(0);
                for(int n=0;n<=3;n++) for(int mask=0; mask<8; mask++){
                    var field=new ArrayList<Card>();
                    var library=new ArrayList<Card>();
                    for(int i=0;i<3;i++){
                        if((mask & (1<<i))!=0)field.add(gate(p,i));
                        if(i<n)library.add(gate(p,i));
                    }
                    library.add(SearchReference.creature(p,"Filler",1,false));
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    p.getZone(ZoneType.Library).setCards(library);
                    for(int active=0;active<players;active++)for(int phase=0;phase<2;phase++){
                        game.getPhaseHandler().devModeSet(phase==0?PhaseType.MAIN2:PhaseType.END_OF_TURN,game.getPlayers().get(active),false,8);
                        MyRandom.setRandom(new Random(7));
                        var play=SpecialCardAi.MazesEnd.consider(p,null).decision()==AiPlayDecision.WillPlay;
                        var target=play?SpecialCardAi.MazesEnd.considerCardToGet(p,null):null;
                        out.printf("%d %d %d %d %d %s%n",players,n,mask,active,phase,target==null?"pass":target.getName());
                    }
                }
            }
        }
    }
}
