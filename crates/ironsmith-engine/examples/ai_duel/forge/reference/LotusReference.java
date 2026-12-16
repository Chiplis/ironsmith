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

public class LotusReference extends Reference {
    public static void main(String[] args)throws Exception {
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.BASIC_TYPES.add("Forest");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        try(var out=new PrintWriter(args[1])){
            var entries=List.of(registered("A"),registered("B"));
            var rules=new GameRules(GameType.Constructed);
            var game=new Game(entries,rules,new Match(rules,entries,"Charge"));
            var p=game.getPlayers().get(0);
            game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,7);
            var lines=java.nio.file.Files.readAllLines(java.nio.file.Path.of(args[0],"cardsfolder","b","black_lotus.txt"));
            var host=Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),p);
            var sa=host.getManaAbilities().getFirst();
            sa.setActivatingPlayer(p);
            for(int small:new int[]{0,20,23,24,25,30})for(int big:new int[]{0,5,6,7,10}){
                var library=new ArrayList<Card>();
                for(int i=0;i<small;i++)library.add(CurveReference.card(p,i%3+1));
                for(int i=0;i<big;i++)library.add(CurveReference.card(p,5+i%2));
                p.getZone(ZoneType.Library).setCards(library);
                for(int mana=0;mana<=4;mana++)for(int taps=0;taps<=mana;taps++){
                    var field=new ArrayList<Card>();
                    field.add(host);
                    for(int i=0;i<mana;i++){
                        var land=CurveReference.card(p,0);
                        land.setTapped(i<taps);
                        field.add(land);
                    }
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    for(int cost=1;cost<=6;cost++){
                        MyRandom.setRandom(new Random(7));
                        var due=new forge.game.mana.ManaCostBeingPaid(forge.card.mana.ManaCost.get(cost));
                        boolean answer=SpecialCardAi.BlackLotus.consider(p,sa,due);
                        out.printf("%d %d %d %d %d %d%n",small,big,mana,taps,cost,answer?1:0);
                    }
                }
            }
        }
    }
}
