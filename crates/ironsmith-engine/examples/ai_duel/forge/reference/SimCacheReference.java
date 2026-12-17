// SPDX-License-Identifier: GPL-3.0-or-later
// SimulationController's effect cache and GameSimulator.resolveStack.
// B rows offer two or three burn, pump or edict spells against one or two
// equal enemy creatures, so a non-improving burn at the top level is skipped
// deeper in the search. P rows resolve doubled entry triggers under
// Panharmonicon, and C rows resolve a cascade from a fixed library.
import forge.ai.*;
import forge.ai.simulation.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.spellability.SpellAbility;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class SimCacheReference extends Reference {
    static Card card(Player p, String... lines) {
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of(lines)), "TST", CardRarity.Common), p);
    }

    static Card creature(Player p, String name, String cost, String pt, String... extra) {
        var lines = new ArrayList<>(List.of("Name:" + name, "ManaCost:" + cost, "Types:Creature", "PT:" + pt));
        lines.addAll(List.of(extra));
        if (extra.length == 0 || !extra[extra.length - 1].startsWith("Oracle:")) lines.add("Oracle:");
        return card(p, lines.toArray(new String[0]));
    }

    static Card spell(Player p, String name) {
        String body = switch (name) {
            case "Ping" -> "DealDamage | ValidTgts$ Any | NumDmg$ 1";
            case "Flame" -> "DealDamage | ValidTgts$ Any | NumDmg$ 2";
            case "Bolt" -> "DealDamage | ValidTgts$ Any | NumDmg$ 3";
            case "Growth" -> "Pump | ValidTgts$ Creature | NumAtt$ +2 | NumDef$ +2";
            case "Edict" -> "Sacrifice | ValidTgts$ Player | SacValid$ Creature";
            default -> throw new IllegalArgumentException(name);
        };
        return card(p, "Name:" + name, "ManaCost:1", "Types:Sorcery",
            "A:SP$ " + body + " | SpellDescription$ " + name + ".", "Oracle:" + name + ".");
    }

    static Card make(Player p, String name) {
        return name.equals("Bear") ? creature(p, "Bear", "1", "2/2") : spell(p, name);
    }

    static Game game() {
        var entries = List.of(registered("A"), registered("B"));
        var rules = new GameRules(GameType.Constructed);
        var game = new Game(entries, rules, new Match(rules, entries, "SimCache"));
        game.getPhaseHandler().devModeSet(PhaseType.MAIN2, game.getPlayers().get(0), false, 5);
        game.setAge(GameStage.Play);
        return game;
    }

    static String describe(SpellAbility sa, Player p, Player q, List<Card> enemies) {
        if (sa == null) return "pass";
        String target = "-";
        for (var sub = sa; sub != null; sub = sub.getSubAbility()) {
            if (!sub.usesTargeting() || sub.getTargets().isEmpty()) continue;
            Object o = sub.getTargets().getTargetEntities().iterator().next();
            if (o == q) target = "opponent";
            else if (o == p) target = "self";
            else if (o instanceof Card c) target = enemies.contains(c) ? "e" + enemies.indexOf(c) : c.getName();
            break;
        }
        return sa.getHostCard().getName() + ":" + target;
    }

    public static void main(String[] args) throws Exception {
        Localizer.getInstance().initialize("en-US", args[0] + "/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.BASIC_TYPES.add("Forest");
        AiProfileUtil.loadAllProfiles(args[0] + "/ai/");
        String[][] hands = {
            {"Ping", "Bolt"}, {"Ping", "Flame"}, {"Flame", "Bolt"},
            {"Ping", "Bolt", "Bear"}, {"Ping", "Flame", "Growth"}, {"Edict", "Bolt"},
        };
        int[][] enemySizes = {{4, 0}, {4, 4}, {3, 3}, {2, 4}};
        String[][] libraries = {{"Cub"}, {"Forest", "Cub"}, {"Giant", "Cub"}, {"Forest", "Forest"}, {"Bolt"}};
        try (var out = new PrintWriter(args[1])) {
            for (String mode : List.of("Experimental", "Default")) {
                profile = mode;
                for (int seed = 0; seed < 4; seed++) {
                    for (int lands = 2; lands <= 3; lands++)
                    for (var hand : hands)
                    for (var sizes : enemySizes) {
                        MyRandom.setRandom(new Random(seed));
                        var game = game();
                        var p = game.getPlayers().get(0);
                        var q = game.getPlayers().get(1);
                        var field = new ArrayList<Card>();
                        for (int i = 0; i < lands; i++) field.add(LandReference.land(p, 4));
                        p.getZone(ZoneType.Battlefield).setCards(field);
                        var enemies = new ArrayList<Card>();
                        for (int n : sizes) if (n > 0) enemies.add(creature(q, "Enemy", "1", n + "/" + n));
                        q.getZone(ZoneType.Battlefield).setCards(enemies);
                        var cards = new ArrayList<Card>();
                        for (String name : hand) cards.add(make(p, name));
                        p.getZone(ZoneType.Hand).setCards(cards);
                        var sa = new SpellAbilityPicker(game, p).chooseSpellAbilityToPlay(null);
                        out.printf("%s %d B %d %s %d %d %s%n", mode, seed, lands, String.join(",", hand),
                            sizes[0], sizes[1], describe(sa, p, q, enemies));
                    }
                    for (boolean pan : new boolean[] {false, true})
                    for (int wardens : new int[] {0, 1, 3})
                    for (int gain : new int[] {3, 5})
                    for (String brute : new String[] {"2/1", "2/2"}) {
                        MyRandom.setRandom(new Random(seed));
                        var game = game();
                        var p = game.getPlayers().get(0);
                        var q = game.getPlayers().get(1);
                        var field = new ArrayList<Card>();
                        for (int i = 0; i < 3; i++) field.add(LandReference.land(p, 4));
                        if (pan) field.add(card(p, "Name:Panharmonicon", "ManaCost:4", "Types:Artifact",
                            "S:Mode$ Panharmonicon | ValidMode$ ChangesZone,ChangesZoneAll | ValidCard$ Permanent.YouCtrl | ValidCause$ Artifact,Creature | Destination$ Battlefield | Description$ Doubles entry triggers.",
                            "Oracle:If an artifact or creature entering causes a triggered ability of a permanent you control to trigger, that ability triggers an additional time."));
                        for (int i = 0; i < wardens; i++) field.add(creature(p, "Warden", "1", "1/1",
                            "T:Mode$ ChangesZone | Origin$ Any | Destination$ Battlefield | ValidCard$ Creature.Other | TriggerZones$ Battlefield | Execute$ TrigGainLife | TriggerDescription$ Whenever another creature enters, you gain 1 life.",
                            "SVar:TrigGainLife:DB$ GainLife | Defined$ You | LifeAmount$ 1",
                            "Oracle:Whenever another creature enters, you gain 1 life."));
                        p.getZone(ZoneType.Battlefield).setCards(field);
                        var cards = new ArrayList<Card>();
                        cards.add(creature(p, "Herald", "3", "1/1",
                            "T:Mode$ ChangesZone | Origin$ Any | Destination$ Battlefield | ValidCard$ Card.Self | Execute$ TrigGainLife | TriggerDescription$ When CARDNAME enters, you gain " + gain + " life.",
                            "SVar:TrigGainLife:DB$ GainLife | Defined$ You | LifeAmount$ " + gain,
                            "Oracle:When Herald enters, you gain " + gain + " life."));
                        cards.add(creature(p, "Brute", "3", brute));
                        p.getZone(ZoneType.Hand).setCards(cards);
                        var sa = new SpellAbilityPicker(game, p).chooseSpellAbilityToPlay(null);
                        out.printf("%s %d P %b %d %d %s %s%n", mode, seed, pan, wardens, gain, brute,
                            describe(sa, p, q, List.of()));
                    }
                    for (int library = 0; library < libraries.length; library++)
                    for (String brute : new String[] {"3/3", "4/4"}) {
                        MyRandom.setRandom(new Random(seed));
                        var game = game();
                        var p = game.getPlayers().get(0);
                        var q = game.getPlayers().get(1);
                        var field = new ArrayList<Card>();
                        for (int i = 0; i < 3; i++) field.add(LandReference.land(p, 4));
                        p.getZone(ZoneType.Battlefield).setCards(field);
                        var enemies = new ArrayList<Card>(List.of(creature(q, "Enemy", "1", "3/3")));
                        q.getZone(ZoneType.Battlefield).setCards(enemies);
                        var top = new ArrayList<Card>();
                        for (String name : libraries[library]) top.add(switch (name) {
                            case "Cub" -> creature(p, "Cub", "2", "3/3");
                            case "Giant" -> creature(p, "Giant", "4", "6/6");
                            case "Forest" -> LandReference.land(p, 4);
                            default -> spell(p, name);
                        });
                        p.getZone(ZoneType.Library).setCards(top);
                        var cards = new ArrayList<Card>();
                        cards.add(creature(p, "Cascader", "3", "2/2", "K:Cascade",
                            "Oracle:Cascade"));
                        cards.add(creature(p, "Brute", "3", brute));
                        p.getZone(ZoneType.Hand).setCards(cards);
                        var sa = new SpellAbilityPicker(game, p).chooseSpellAbilityToPlay(null);
                        out.printf("%s %d C %s %s %s%n", mode, seed, String.join(",", libraries[library]), brute,
                            describe(sa, p, q, enemies));
                    }
                }
            }
        }
    }
}
