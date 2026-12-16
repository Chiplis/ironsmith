// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.card.*;
import forge.card.mana.ManaCost;
import forge.game.*;
import forge.game.card.Card;
import forge.game.card.CounterEnumType;
import forge.game.ability.AbilityFactory;
import forge.game.zone.ZoneType;
import forge.util.*;
import java.io.PrintWriter;
import java.util.List;

public class SpecialReference extends Reference {
    public static void main(String[] args) throws Exception {
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        try (var out=new PrintWriter(args[1])) {
            for (String name:List.of("Default","Experimental")) {
                profile = name;
                var players = List.of(registered("A"),registered("B"));
                var rules = new GameRules(GameType.Constructed);
                var game = new Game(players,rules,new Match(rules,players,"Special"));
                var ai=game.getPlayers().get(0);
                var ring=fixture(ai,false,0,0,"");
                ring.setType(CardType.parse("Artifact",false));
                ai.getZone(ZoneType.Battlefield).setCards(List.of(ring));
                var activate = AbilityFactory.getAbility("AB$ PutCounter | Cost$ T | Defined$ Self | CounterType$ BURDEN | CounterNum$ 1 | SpellDescription$ Burden",ring);
                activate.setActivatingPlayer(ai);
                for (int hand:new int[]{0,3,6,7}) {
                    ai.getZone(ZoneType.Hand).setCards(SpellReference.cards(ai,hand));
                    for (int life:new int[]{3,4,5,6,12}) {
                        ai.setLife(life,null);
                        for (int burden:new int[]{0,1,3,4,5,7}) {
                            ring.setCounters(CounterEnumType.BURDEN,burden);
                            var result = SpecialCardAi.TheOneRing.consider(ai,activate);
                            out.printf("burden %s %d %d %d %b%n",profile,hand,life,burden,result.willingToPlay());
                        }
                    }
                }
                var force=fixture(ai,false,0,0,"");
                force.setType(CardType.parse("Instant",false));
                force.setManaCost(ManaCost.get(5));
                force.setColor(ColorSet.fromNames("U"));
                for (int mode:new int[]{0,1}) {
                    String price=mode==0?"3 U U":"PayLife<1> ExileFromHand<1/Card.Blue+Other>";
                    var sa=AbilityFactory.getAbility("SP$ Counter | Cost$ "+price+" | TargetType$ Spell | ValidTgts$ Card | SpellDescription$ Counter",force);
                    sa.setActivatingPlayer(ai);
                    for (int otherBlue:new int[]{0,1}) {
                        for (int cost:new int[]{0,1,2,3,4,5}) {
                            var pitch=fixture(ai,false,1,1,"");
                            pitch.setManaCost(ManaCost.get(cost));
                            pitch.setColor(ColorSet.fromNames(otherBlue==0?"G":"U"));
                            ai.getZone(ZoneType.Hand).setCards(List.of(force,pitch));
                            out.printf("pitch %s %d %d %d %b%n",profile,mode,otherBlue,cost,SpecialCardAi.ForceOfWill.consider(ai,sa));
                        }
                    }
                }
            }
        }
    }
}
