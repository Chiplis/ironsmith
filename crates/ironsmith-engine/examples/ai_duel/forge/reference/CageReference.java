// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.card.CounterEnumType;
import forge.game.combat.Combat;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class CageReference extends Reference {
    static Card card(Player p,int type) {
        var lines=new ArrayList<>(List.of("Name:Choice"+type,"ManaCost:2","Oracle:Choice."));
        lines.add(type==0 || type==4 ? "Types:Creature" :type==1||type==5?"Types:Artifact":"Types:Enchantment");
        if(type==0||type==4)lines.add("PT:2/2");
        if(type==5)lines.add("A:AB$ Mana | Cost$ T | Produced$ G | SpellDescription$ Add {G}.");
        if(type==2||type==4)lines.add("A:AB$ Draw | Cost$ 1 | NumCards$ 1 | SpellDescription$ Draw a card.");
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),p);
    }
    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        profile="Default";
        var entries=List.of(registered("A"),registered("B"));
        var rules=new GameRules(GameType.Constructed);
        var game=new Game(entries,rules,new Match(rules,entries,"Cage"));
        var p=game.getPlayers().get(0);
        var q=game.getPlayers().get(1);
        try(var out=new PrintWriter(args[1])){
            for(String pattern:List.of("0123","0124","0125","45","54","44","55","5124","0415","2540","4205","01")){
                var offered=new forge.game.card.CardCollection();
                for(char c:pattern.toCharArray())offered.add(card(p,c-'0'));
                for(int first=0;first<=4;first++)for(int second=0;second<=4;second++){
                    var mine=new ArrayList<Card>();
                    var theirs=new ArrayList<Card>();
                    for(int i:new int[]{4,5}){
                        int mode=i==4?first:second;
                        if(mode==0)continue;
                        var exiled=card(mode<=2?p:q,i);
                        if(mode%2==0)exiled.setCounters(CounterEnumType.CAGE,1);
                        (mode<=2?mine:theirs).add(exiled);
                    }
                    p.getZone(ZoneType.Exile).setCards(mine);
                    q.getZone(ZoneType.Exile).setCards(theirs);
                    var answer=SpecialCardAi.MairsilThePretender.considerCardFromList(offered);
                    out.printf("%s %d %d %d%n",pattern,first,second,answer==null?-1:offered.indexOf(answer));
                }
            }
        }
    }
}
