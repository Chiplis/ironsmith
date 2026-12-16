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

public class DelayReference extends Reference {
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
            for (int life:new int[]{3,8,20}) {
                for (int n:new int[]{0,1,3,4}) for (int m:new int[]{0,2,5}) {
                    MyRandom.setRandom(new java.util.Random(7));
                    var entries = List.of(registered("A"),registered("B"));
                    var rules = new GameRules(GameType.Constructed);
                    var game = new Game(entries,rules,new Match(rules,entries,"Search"));
                    var p = game.getPlayers().get(0);
                    game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,5);
                    var forest=CardRules.fromScript(List.of("Name:Forest","ManaCost:no cost","Types:Basic Land Forest","Oracle:"));
                    var field=new java.util.ArrayList<Card>();
                    field.add(Card.fromPaperCard(new PaperCard(forest,"TST",CardRarity.Common),p));
                    if(m>0) field.add(creature(p,"Attacker",m,false));
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    for(var c:field) c.setSickness(false);
                    var q=game.getPlayers().get(1);
                    q.setLife(life,null);
                    var enemies = new java.util.ArrayList<Card>();
                    if (n>0) enemies.add(creature(q,"Enemy",n,false));
                    q.getZone(ZoneType.Battlefield).setCards(enemies);
                    var spell = CardRules.fromScript(List.of("Name:Flame","ManaCost:1","Types:Instant",
                        "A:SP$ DealDamage | Cost$ 1 | ValidTgts$ Creature,Player | NumDmg$ 3 | SpellDescription$ Deal damage.",
                        "Oracle:Flame deals 3 damage to any target."));
                    var card=Card.fromPaperCard(new PaperCard(spell,"TST",CardRarity.Common),p);
                    p.getZone(ZoneType.Hand).setCards(List.of(card));
                    var picker = new SpellAbilityPicker(game,p);
                    var sa=picker.chooseSpellAbilityToPlay(null);
                    var target=sa==null ? null : sa.getTargets().getTargetEntities().iterator().next();
                    out.printf("%d %d %d %s%n",life,n,m,target==null?"pass":target==q?"opponent":target instanceof Card ? ((Card)target).getName():"self");
                }
            }
        }
    }
}

