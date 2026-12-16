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

public class SearchReference extends Reference {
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
            for (int phase:new int[]{1,2}) {
                for (int n:new int[]{1,3,6}) for (int m:new int[]{0,2,5}) for (boolean haste:new boolean[]{false,true}) {
                    MyRandom.setRandom(new java.util.Random(7));
                    var entries = List.of(registered("A"),registered("B"));
                    var rules = new GameRules(GameType.Constructed);
                    var game = new Game(entries,rules,new Match(rules,entries,"Search"));
                    var p = game.getPlayers().get(0);
                    game.getPhaseHandler().devModeSet(phase==1 ? PhaseType.MAIN1 : PhaseType.MAIN2,p,false,5);
                    var forest=CardRules.fromScript(List.of("Name:Forest","ManaCost:no cost","Types:Basic Land Forest","Oracle:"));
                    p.getZone(ZoneType.Battlefield).setCards(List.of(Card.fromPaperCard(new PaperCard(forest,"TST",CardRarity.Common),p)));
                    var first=creature(p,"Probe",n,haste);
                    p.getZone(ZoneType.Hand).setCards(m==0 ? List.of(first) : List.of(first,creature(p,"Other",m,false)));
                    var picker = new SpellAbilityPicker(game,p);
                    var sa=picker.chooseSpellAbilityToPlay(null);
                    out.printf("%d %d %d %b %s%n",phase,n,m,haste,sa==null?"pass":sa.getHostCard().getName());
                }
            }
        }
    }
}
