// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.card.CardType;
import forge.game.*;
import forge.game.card.Card;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.zone.ZoneType;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class ResourceReference extends StrategyReference {
    static List<Card> lands(Player p,int count) {
        var cards=creatures(p,count+1);
        for(int i=0;i<cards.size();i++) cards.get(i).setType(CardType.parse(i==count?"Basic Land":"Land",false));
        return cards;
    }
    public static void main(String[] args)throws Exception {
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var entries=List.of(registered("A"),registered("B"));
        var rules=new GameRules(GameType.Constructed);
        var game=new Game(entries,rules,new Match(rules,entries,"Resources"));
        var p=game.getPlayers().get(0);
        var q=game.getPlayers().get(1);
        var ph=game.getPhaseHandler();
        try(var out=new PrintWriter(args[1])){
            for(int turn:new int[]{9,10,20}) for(int a=0;a<=4;a++) for(int b=0;b<=4;b++){
                ph.devModeSet(PhaseType.MAIN2,p,false,turn);
                p.getZone(ZoneType.Battlefield).setCards(lands(p,a));
                q.getZone(ZoneType.Battlefield).setCards(lands(q,b));
                for(int mine:new int[]{3,6,20}) for(int theirs:new int[]{2,7,10,20}) {
                    p.setLife(mine,null);
                    q.setLife(theirs,null);
                    MyRandom.setRandom(new Random(7));
                    out.printf("lands %d %d %d %d %d %b%n",turn,a,b,mine,theirs,SpecialCardAi.PriceOfProgress.consider(p,null).willingToPlay());
                }
            }
            p.setLife(20,null);
            q.setLife(20,null);
            q.getZone(ZoneType.Battlefield).setCards(List.of());
            var source=fixture(p,false,0,0,"");
            source.setName("Necropotence");
            p.getZone(ZoneType.Battlefield).setCards(List.of(source));
            for(int n:new int[]{0,3}) for(int hand=0;hand<=9;hand++) for(int pending:new int[]{0,1,3}){
                p.getZone(ZoneType.Library).setCards(creatures(p,n));
                p.getZone(ZoneType.Hand).setCards(creatures(p,hand));
                var exile=creatures(p,pending);
                p.getZone(ZoneType.Exile).setCards(exile);
                for(var c:exile) { c.setFaceDown(true); c.setExiledWith(source); }
                for(int phase=0;phase<4;phase++){
                    ph.devModeSet(phase==0?PhaseType.MAIN1:phase==3?PhaseType.END_OF_TURN:PhaseType.MAIN2,phase<2?p:q,false,6);
                    out.printf("exile %d %d %d %d %b%n",n,hand,pending,phase,SpecialCardAi.Necropotence.consider(p,null).willingToPlay());
                }
            }
        }
    }
}
