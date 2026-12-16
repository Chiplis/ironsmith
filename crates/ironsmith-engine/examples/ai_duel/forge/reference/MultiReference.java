// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.ai.simulation.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.*;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.List;

public class MultiReference extends Reference {
    static Card creature(Player p, String name, int size, boolean haste) {
        var rules = CardRules.fromScript(List.of("Name:"+name,"ManaCost:1","Types:Creature","PT:"+size+"/"+size,haste?"K:Haste":"Oracle:"));
        return Card.fromPaperCard(new PaperCard(rules, "TST", CardRarity.Common),p);
    }
    public static void main(String[] args) throws Exception {
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.BASIC_TYPES.add("Forest");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        try (var out = new PrintWriter(args[1])) {
            for (int ally:new int[]{0,3}) {
                for (int third:new int[]{0,1,4}) for (int n:new int[]{1,3,6}) for (int m:new int[]{0,2,5}) {
                    MyRandom.setRandom(new java.util.Random(7));
                    var entries = List.of(registered("A"),registered("B"));
                    var rules = new GameRules(GameType.Constructed);
                    var game = new Game(entries,rules,new Match(rules,entries,"Search"));
                    var p = game.getPlayers().get(0);
                    game.getPhaseHandler().devModeSet(PhaseType.MAIN2,p,false,5);
                    var forest=CardRules.fromScript(List.of("Name:Forest","ManaCost:no cost","Types:Basic Land Forest","Oracle:"));
                    p.getZone(ZoneType.Battlefield).setCards(List.of(Card.fromPaperCard(new PaperCard(forest,"TST",CardRarity.Common),p)));
                    var q=game.getPlayers().get(1);
                    if(ally>0){
                        var own=new java.util.ArrayList<Card>(p.getCardsIn(ZoneType.Battlefield));
                        own.add(creature(p,"Ally",ally,false));
                        p.getZone(ZoneType.Battlefield).setCards(own);
                    }
                    var enemies = new java.util.ArrayList<Card>();
                    if (n>0) enemies.add(creature(q,"Enemy",n,false));
                    if (m>0) enemies.add(creature(q,"Second",m,false));
                    if(third>0)enemies.add(creature(q,"Third",third,false));
                    q.getZone(ZoneType.Battlefield).setCards(enemies);
                    var spell = CardRules.fromScript(List.of("Name:Flame","ManaCost:1","Types:Sorcery",
                        "A:SP$ Destroy | Cost$ 1 | ValidTgts$ Creature | TargetMin$ 0 | TargetMax$ 2 | SpellDescription$ Destroy.",
                        "Oracle:Destroy up to two target creatures."));
                    var card=Card.fromPaperCard(new PaperCard(spell,"TST",CardRarity.Common),p);
                    p.getZone(ZoneType.Hand).setCards(List.of(card));
                    var picker = new SpellAbilityPicker(game,p);
                    var sa=picker.chooseSpellAbilityToPlay(null);
                    String names=sa==null?"pass":sa.getTargets().getTargetCards().stream().map(Card::getName).collect(java.util.stream.Collectors.joining(","));
                    out.printf("%d %d %d %d %s%n",ally,n,m,third,names);
                }
            }
        }
    }
}

