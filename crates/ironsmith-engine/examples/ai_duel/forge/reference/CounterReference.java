// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.card.CardType;
import forge.card.mana.ManaCost;
import forge.game.*;
import forge.game.ability.AbilityFactory;
import forge.game.phase.PhaseType;
import forge.game.zone.ZoneType;
import forge.util.*;
import java.io.PrintWriter;
import java.util.List;
import java.util.Random;

public class CounterReference extends Reference {
    static final String[] SPELLS = {
        "Draw | NumCards$ 2", "DealDamage | NumDmg$ 2 | ValidTgts$ Any",
        "Destroy | ValidTgts$ Creature", "Pump | NumAtt$ +2 | NumDef$ +2 | ValidTgts$ Creature",
        "Counter | TargetType$ Spell | ValidTgts$ Card", "GainLife | LifeAmount$ 2",
        "ChangeZone | Origin$ Battlefield | Destination$ Hand | ValidTgts$ Creature"
    };
    static void check(int action, int cost, int seed, PrintWriter out) {
        MyRandom.setRandom(new Random(seed));
        var entries = List.of(registered("A"),registered("B"));
        var rules = new GameRules(GameType.Constructed);
        var game = new Game(entries, rules, new Match(rules, entries, "Counters"));
        var ai = game.getPlayers().get(0);
        var enemy = game.getPlayers().get(1);
        game.getPhaseHandler().devModeSet(PhaseType.MAIN2, enemy, false, 6);
        var response = fixture(ai, false, 0, 0, "");
        response.setType(CardType.parse("Instant",false));
        response.setManaCost(ManaCost.get(2));
        response.setName("Response");
        ai.getZone(ZoneType.Hand).setCards(List.of(response));
        var counter = AbilityFactory.getAbility("SP$ Counter | Cost$ 2 | TargetType$ Spell | ValidTgts$ Card | SpellDescription$ Counter target spell.", response);
        counter.setActivatingPlayer(ai);
        var spell = fixture(enemy,false,0,0,"");
        spell.setType(CardType.parse("Instant",false));
        spell.setManaCost(ManaCost.get(cost));
        spell.setName("Spell");
        var sa = AbilityFactory.getAbility("SP$ " + SPELLS[action] + " | Cost$ " + cost + " | SpellDescription$ Example", spell);
        sa.setActivatingPlayer(enemy);
        if (action == 1) {
            sa.getTargets().add(ai);
        } else if (action == 2 || action == 3 || action == 6) {
            var creature = fixture(ai,false,2,2,"");
            ai.getZone(ZoneType.Battlefield).setCards(List.of(creature));
            sa.getTargets().add(creature);
        } else if (action == 4) {
            var initial = fixture(ai,false,0,0,"");
            initial.setType(CardType.parse("Instant",false));
            var draw = AbilityFactory.getAbility("SP$ Draw | NumCards$ 2 | Cost$ 2 | SpellDescription$ Initial", initial);
            draw.setActivatingPlayer(ai);
            game.getStack().add(draw);
            sa.getTargets().add(game.getStack().peekAbility());
        }
        game.getStack().add(sa);
        if (game.getStack().isEmpty() || game.getStack().peekAbility().getHostCard() != spell) {
            throw new AssertionError("Missing spell " + action);
        }
        MyRandom.setRandom(new Random(seed));
        var result = SpellApiToAi.Converter.get(counter).canPlayWithSubs(ai,counter);
        out.printf("%s %d %d %d %s%n",profile,action,cost,seed,
            result.willingToPlay() ? "cast" : result.decision().name());
    }
    public static void main(String[] args) throws Exception {
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty = java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path = empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        try (var out=new PrintWriter(args[1])) {
            for (String name : List.of("Default","Cautious","Reckless","Experimental")) {
                profile = name;
                for (int action=0;action<SPELLS.length;action++) {
                    for (int cost=0;cost<=4;cost++) {
                        for (int seed : new int[]{7, 4096, 42, 77}) check(action,cost,seed,out);
                    }
                }
            }
        }
    }
}
