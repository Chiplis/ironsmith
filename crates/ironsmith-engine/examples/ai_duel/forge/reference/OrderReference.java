// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.*;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class OrderReference extends Reference {
    static Card fixture(Player p, int i) {
        String[] costs={"0","1","2","3","4","5","6","0","2","4","5","1"};
        String[] powers={"1","4","2","5","1","2","6"};
        var lines=new ArrayList<>(List.of("Name:Choice"+i,"ManaCost:"+costs[i],"Oracle:Example."));
        if(i<powers.length) {
            lines.add("Types:Creature");
            lines.add("PT:"+powers[i]+"/"+powers[i]);
            if(i==2) lines.add("K:Flying");
            if(i==5) lines.add("K:Haste");
        } else {
            lines.add("Types:Sorcery");
            if(i!=11) lines.add("A:SP$ Draw | Cost$ "+costs[i]+" | NumCards$ 2 | SpellDescription$ Draw two cards.");
            else lines.add("A:SP$ DestroyAll | Cost$ 1 | ValidCards$ Creature | SpellDescription$ Destroy all creatures.");
        }
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),p);
    }
    public static void main(String[] args)throws Exception {
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var entries=List.of(registered("A"),registered("B"));
        var rules=new GameRules(GameType.Constructed);
        var game=new Game(entries,rules,new Match(rules,entries,"Ordering"));
        var p=game.getPlayers().get(0);
        game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,5);
        var cards=new CardCollection();
        for (int i=0;i<12;i++) cards.add(fixture(p,i));
        p.getZone(ZoneType.Hand).setCards(cards);
        var all=ComputerUtilAbility.getSpellAbilities(cards,p);
        if(all.size()!=cards.size()) throw new AssertionError(all);
        try(var out=new PrintWriter(args[1])){
            for(int i=0;i<7;i++) {
                var sa=all.get(i);
                sa.setActivatingPlayer(p);
                out.printf("main %d %b%n",i,ComputerUtil.castPermanentInMain1(p,sa));
            }
            var ids=new ArrayList<Integer>();
            for(int i=0;i<12;i++) ids.add(i);
            var random=new Random(77);
            for(int j=0;j<192;j++){
                Collections.shuffle(ids,random);
                var offered=ids.subList(0,2+j%11);
                var spells=new ArrayList<forge.game.spellability.SpellAbility>();
                for(int i:offered) spells.add(all.get(i));
                spells.sort(ComputerUtilAbility.saEvaluator);
                ComputerUtilAbility.sortCreatureSpells(spells);
                out.print("sort");
                for(int i:offered) out.print(" "+i);
                out.print(" =");
                for(var sa:spells) out.print(" "+sa.getHostCard().getName().substring(6));
                out.println();
            }
        }
    }
}
