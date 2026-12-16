// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.zone.ZoneType;
import forge.util.*;
import java.io.PrintWriter;
import java.util.ArrayList;
import java.util.List;

public class StrategyReference extends Reference {
    static List<Card> creatures(Player p, int count) {
        var cards=new ArrayList<Card>();
        for(int i=0;i<count;i++) cards.add(fixture(p,false,3,3,""));
        return cards;
    }
    public static void main(String[] args) throws Exception {
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        try (var out=new PrintWriter(args[1])) {
            for(int players:new int[]{2,3}) {
                var entries=new ArrayList<forge.game.player.RegisteredPlayer>();
                for(int i=0;i<players;i++) entries.add(registered("P"+i));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Strategy"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                var ph=game.getPhaseHandler();
                ph.devModeSet(PhaseType.MAIN2,p,false,5);
                if(players==3) game.getPlayers().get(2).getZone(ZoneType.Hand).setCards(creatures(game.getPlayers().get(2),8));
                for(int a=1;a<=8;a++) {
                    p.getZone(ZoneType.Hand).setCards(creatures(p,a));
                    for(int b:new int[]{0,2,4,6,7,9,12}) {
                        q.getZone(ZoneType.Hand).setCards(creatures(q,b));
                        out.printf("wheel %d %d %d %b%n",players,a,b,SpecialCardAi.Timetwister.consider(p,null).willingToPlay());
                    }
                }
                if(players==3) {
                    var r=game.getPlayers().get(2);
                    r.getZone(ZoneType.Battlefield).setCards(creatures(r,1));
                    r.getZone(ZoneType.Graveyard).setCards(creatures(r,2));
                }
                for(int a=0;a<=2;a++) for(int b=0;b<=4;b++) {
                    p.getZone(ZoneType.Battlefield).setCards(creatures(p,a));
                    p.getZone(ZoneType.Graveyard).setCards(creatures(p,b));
                    for(int c=0;c<=2;c++) for(int d=0;d<=2;d++) {
                        q.getZone(ZoneType.Battlefield).setCards(creatures(q,c));
                        q.getZone(ZoneType.Graveyard).setCards(creatures(q,d));
                        out.printf("exchange %d %d %d %d %d %b%n",players,a,b,c,d,SpecialCardAi.LivingDeath.consider(p,null).willingToPlay());
                    }
                }
                if(players!=2) continue;
                for(int a=0;a<=9;a++) {
                    p.getZone(ZoneType.Hand).setCards(creatures(p,a));
                    out.printf("brooch %d %b%n",a,SpecialCardAi.NullBrooch.consider(p,null));
                    for(int n:new int[]{0,1,20}) for(int phase=0;phase<3;phase++) {
                        ph.devModeSet(phase==2?PhaseType.END_OF_TURN:PhaseType.MAIN2,phase==0?p:q,false,5);
                        p.getZone(ZoneType.Library).setCards(creatures(p,n));
                        out.printf("bargain %d %d %d %b%n",a,n,phase,SpecialCardAi.YawgmothsBargain.consider(p,null));
                    }
                }
            }
        }
    }
}
