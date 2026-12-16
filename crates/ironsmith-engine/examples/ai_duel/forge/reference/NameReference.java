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

public class NameReference extends Reference {
    static Card option(forge.game.player.Player p,String name,int index) {
        String type=index>=6?"Planeswalker":index==5?"Artifact":"Creature";
        int cost=index==7?6:index==6?3:2;
        List<String> lines=new ArrayList<>(List.of("Name:"+name,"ManaCost:"+cost,"Types:"+type,"Oracle:Test."));
        if(type.equals("Creature"))lines.add("PT:"+index+"/"+index);
        if(type.equals("Planeswalker"))lines.add("Loyalty:4");
        if(index==1)lines.add("A:AB$ Mana | Cost$ T | Produced$ G | SpellDescription$ Add G.");
        if(index>=2)lines.add("A:AB$ Draw | Cost$ 2 | NumCards$ 1 | SpellDescription$ Draw a card.");
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),p);
    }
    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var entries=List.of(registered("A"),registered("B"),registered("C"));
        var rules=new GameRules(GameType.Constructed);
        var game=new Game(entries,rules,new Match(rules,entries,"Name"));
        var p=game.getPlayers().get(0);
        var q=game.getPlayers().get(1);
        var r=game.getPlayers().get(2);
        var source=option(p,"Restriction",5);
        var sa=source.getSpellAbilities().get(0);
        sa.setActivatingPlayer(p);
        p.getZone(ZoneType.Battlefield).setCards(List.of(source,option(p,"Ours",7)));
        game.getPhaseHandler().devModeSet(PhaseType.MAIN2,p,false,10);
        try(var out=new PrintWriter(args[1])){
            for(int a=0;a<=7;a++)for(int b=0;b<=7;b++)for(int c:new int[]{0,1,2,4,6,7}){
                var first=new ArrayList<Card>();
                if(a>0)first.add(option(q,"First",a));
                if(b>0)first.add(option(q,"Second",b));
                q.getZone(ZoneType.Battlefield).setCards(first);
                r.getZone(ZoneType.Battlefield).setCards(c==0?List.of():List.of(option(r,"Third",c)));
                // Collections.shuffle is unseeded for ties between artifacts.
                if(a==5&&b==5&&c<2)continue;
                var answer=SpecialCardAi.PithingNeedle.chooseCard(p,sa);
                out.printf("%d %d %d %s%n",a,b,c,answer);
            }
        }
    }
}
