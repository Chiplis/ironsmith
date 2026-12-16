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

public class MixedReference extends Reference {
    static Card creature(Player p, String name, int size, boolean haste) {
        var rules = CardRules.fromScript(List.of("Name:"+name,"ManaCost:1","Types:Creature","PT:"+size+"/"+size,haste?"K:Haste":"Oracle:"));
        return Card.fromPaperCard(new PaperCard(rules, "TST", CardRarity.Common),p);
    }
    public static void main(String[] args) throws Exception {
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.BASIC_TYPES.add("Forest");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        // The pinned simulator throws in ensureGameCopyScoreMatches on
        // the equal-power trade below. Keep it separately reproducible.
        boolean reproduce = args.length > 2 && args[2].equals("--repro-copy");
        try (var out = new PrintWriter(args[1])) {
            for(int phase:new int[]{1,2})for(int life:new int[]{3,9,20}){
                for(int n:(reproduce ? new int[]{2} : new int[]{0,1,5}))for(boolean haste:new boolean[]{false,true})
                for(int mana:new int[]{2,3})for(int pos:new int[]{0,2}){
                    if(reproduce && !(phase==1 && life==9 && haste && mana==3 && pos==0)) continue;
                    MyRandom.setRandom(new java.util.Random(7));
                    var entries = List.of(registered("A"),registered("B"));
                    var rules = new GameRules(GameType.Constructed);
                    var game = new Game(entries,rules,new Match(rules,entries,"Search"));
                    var p = game.getPlayers().get(0);
                    game.getPhaseHandler().devModeSet(phase==1?PhaseType.MAIN1:PhaseType.MAIN2,p,false,5);
                    var field=new java.util.ArrayList<Card>();
                    for(int i=0;i<mana;i++) field.add(LandReference.land(p,4));
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    var q=game.getPlayers().get(1);
                    q.setLife(life,null);
                    var enemies = new java.util.ArrayList<Card>();
                    if (n>0) enemies.add(creature(q,"Enemy",n,false));
                    q.getZone(ZoneType.Battlefield).setCards(enemies);
                    var spell = CardRules.fromScript(List.of("Name:Flame","ManaCost:1","Types:Sorcery",
                        "A:SP$ DealDamage | Cost$ 1 | ValidTgts$ Creature,Player | NumDmg$ 3 | SpellDescription$ Deal damage.",
                        "Oracle:Flame deals 3 damage to any target."));
                    var card=Card.fromPaperCard(new PaperCard(spell,"TST",CardRarity.Common),p);
                    var hand=new java.util.ArrayList<Card>();
                    hand.add(creature(p,"Alpha",2,haste));
                    hand.add(creature(p,"Beta",4,false));
                    hand.add(pos,card);
                    p.getZone(ZoneType.Hand).setCards(hand);
                    var picker = new SpellAbilityPicker(game,p);
                    var sa=picker.chooseSpellAbilityToPlay(null);
                    var target=sa==null||!sa.usesTargeting()?null:sa.getTargets().getTargetEntities().iterator().next();
                    out.printf("%d %d %d %b %d %d %s %s %d%n",phase,life,n,haste,mana,pos,
                        sa==null?"pass":sa.getHostCard().getName(),target==null?"-":target==q?"opponent":target instanceof Card ? ((Card)target).getName():"self",
                        sa==null?0:picker.getPlan().getDecisions().size());
                }
            }
        }
    }
}

