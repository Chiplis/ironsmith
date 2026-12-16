// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.combat.Combat;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class FlashReference extends Reference {
    static Card source(Player p,int variant) {
        var lines=new ArrayList<>(List.of("Name:Scout","ManaCost:2","Types:"+(variant==3?"Legendary ":"")+"Creature",
            "PT:2/"+(variant==4?0:2),"Oracle:Scout.","K:Flash"));
        if(variant==1)lines.add("K:Haste");
        if(variant==2){
            lines.add("T:Mode$ ChangesZone | Origin$ Any | Destination$ Battlefield | ValidCard$ Card.Self | Execute$ Entry | TriggerDescription$ Gain life.");
            lines.add("SVar:Entry:DB$ GainLife | Defined$ You | LifeAmount$ 2");
        }
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),p);
    }
    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.BASIC_TYPES.add("Forest");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        try(var out=new PrintWriter(args[1])){
            for(String name:List.of("Default","Cautious","Reckless","Experimental")){
                profile=name;
                var entries=List.of(registered("A"),registered("B"),registered("C"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Flash"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                var r=game.getPlayers().get(2);
                PhaseType[] steps={PhaseType.UPKEEP,PhaseType.MAIN1,PhaseType.MAIN2,PhaseType.END_OF_TURN,
                    PhaseType.MAIN1,PhaseType.COMBAT_BEGIN,PhaseType.COMBAT_DECLARE_ATTACKERS,PhaseType.COMBAT_DECLARE_BLOCKERS,
                    PhaseType.MAIN2,PhaseType.END_OF_TURN,PhaseType.END_OF_TURN};
                for(int variant=0;variant<5;variant++){
                    var card=source(p,variant);
                    var ability=card.getSpellPermanent();
                    ability.setActivatingPlayer(p);
                    for(int setup=0;setup<4;setup++){
                        var hand=new ArrayList<Card>();
                        hand.add(card);
                        if(setup==3) for(int i=0;i<7;i++)hand.add(LandReference.land(p,4));
                        p.getZone(ZoneType.Hand).setCards(hand);
                        p.getZone(ZoneType.Battlefield).setCards(setup==1?List.of(source(p,variant)):List.of());
                        var attacker=CurveReference.card(q,3);
                        q.getZone(ZoneType.Battlefield).setCards(List.of(attacker));
                        p.setLife(setup==2?3:20,null);
                        for(int phase=0;phase<steps.length;phase++){
                            game.getPhaseHandler().devModeSet(steps[phase],phase<4?p:phase==10?r:q,false,7);
                            if(phase==6||phase==7){
                                var combat=new Combat(q);
                                game.getPhaseHandler().setCombat(combat);
                                combat.addAttacker(attacker,p);
                            } else game.getPhaseHandler().setCombat(null);
                            for(int seed:new int[]{13,61,197,67,58}){
                                MyRandom.setRandom(new Random(seed));
                                var result=SpellApiToAi.Converter.get(ability).canPlayWithSubs(p,ability);
                                out.printf("%s %d %d %d %d %s%n",name,variant,setup,phase,seed,result.willingToPlay()?"cast":result.decision().name());
                            }
                        }
                    }
                }
            }
        }
    }
}
