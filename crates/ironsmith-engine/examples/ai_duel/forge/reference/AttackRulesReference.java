// SPDX-License-Identifier: GPL-3.0-or-later
// Attack taxes, attack limits, exalted and banding. Each row runs the Java
// attack declaration (AiController.declareAttackers, which also calls
// reinforceWithBanding) and then pays the attack costs in declaration
// order the way PhaseHandler.declareAttackersTurnBasedAction does.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.combat.Combat;
import forge.game.combat.CombatUtil;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class AttackRulesReference extends Reference {
    static final Map<String, CardRules> scripts = new HashMap<>();

    static void define(String name, String... lines) {
        var all = new ArrayList<String>();
        all.add("Name:" + name);
        all.addAll(List.of(lines));
        all.add("Oracle:" + name);
        scripts.put(name, CardRules.fromScript(all));
    }

    static Card make(Player p, String name, boolean ready) {
        var card = Card.fromPaperCard(new PaperCard(scripts.get(name), "TST", CardRarity.Common), p);
        card.setSickness(!ready);
        return card;
    }

    static void definitions() {
        define("Propaganda", "ManaCost:2 U", "Types:Enchantment",
            "S:Mode$ CantAttackUnless | ValidCard$ Creature | Target$ You | Cost$ 2 | Description$ Tax.");
        define("Ghostly Prison", "ManaCost:2 W", "Types:Enchantment",
            "S:Mode$ CantAttackUnless | ValidCard$ Creature | Target$ You | Cost$ 2 | Description$ Tax.");
        define("Sphere of Safety", "ManaCost:4 W", "Types:Enchantment",
            "S:Mode$ CantAttackUnless | ValidCard$ Creature | Target$ You,Planeswalker.YouCtrl | Cost$ X | Description$ Tax.",
            "SVar:X:Count$Valid Enchantment.YouCtrl");
        define("Silent Arbiter", "ManaCost:4", "Types:Artifact Creature Construct", "PT:1/5",
            "S:Mode$ AttackRestrict | MaxAttackers$ 1 | Description$ One attacker.",
            "S:Mode$ BlockRestrict | MaxBlockers$ 1 | Description$ One blocker.");
        define("Crawlspace", "ManaCost:3", "Types:Artifact",
            "S:Mode$ AttackRestrict | MaxAttackers$ 2 | ValidDefender$ You | Description$ Two attackers.");
        define("Noble Hierarch", "ManaCost:G", "Types:Creature Human Druid", "PT:0/1", "K:Exalted",
            "A:AB$ Mana | Cost$ T | Produced$ G | SpellDescription$ Add {G}.");
        define("Sublime Archangel", "ManaCost:2 W W", "Types:Creature Angel", "PT:4/3", "K:Flying", "K:Exalted",
            "S:Mode$ Continuous | Affected$ Creature.Other+YouCtrl | AddKeyword$ Exalted | Description$ Exalted.");
        define("Rafiq of the Many", "ManaCost:1 G W U", "Types:Legendary Creature Human Knight", "PT:3/3", "K:Exalted",
            "T:Mode$ Attacks | ValidCard$ Creature.YouCtrl | Alone$ True | TriggerZones$ Battlefield | Execute$ TrigPump | TriggerDescription$ Double strike.",
            "SVar:TrigPump:DB$ Pump | Defined$ TriggeredAttackerLKICopy | KW$ Double Strike");
        define("Benalish Hero", "ManaCost:W", "Types:Creature Human Soldier", "PT:1/1", "K:Banding");
        define("Shield Bearer", "ManaCost:1 W", "Types:Creature Human Soldier", "PT:0/3", "K:Banding");
        define("Vigil Hero", "ManaCost:1 W", "Types:Creature Human Soldier", "PT:1/1", "K:Vigilance", "K:Banding");
        define("Herald", "ManaCost:1 W", "Types:Creature Human Soldier", "PT:2/2",
            "T:Mode$ Attacks | ValidCard$ Card.Self | Execute$ TrigGain | TriggerDescription$ Gain 1.",
            "SVar:TrigGain:DB$ GainLife | Defined$ You | LifeAmount$ 1");
        define("Bear", "ManaCost:2 G", "Types:Creature Bear", "PT:3/3");
        define("Trampler", "ManaCost:2 G", "Types:Creature Beast", "PT:3/3", "K:Trample");
        define("Ghost", "ManaCost:2 U", "Types:Creature Illusion", "PT:2/2",
            "S:Mode$ CantBlockBy | ValidAttacker$ Creature.Self | Description$ Unblockable.");
        define("Bird", "ManaCost:2 W", "Types:Creature Bird", "PT:3/3", "K:Flying");
        define("Scout", "ManaCost:1 G", "Types:Creature Elf", "PT:2/2");
        define("Wisp", "ManaCost:1 W", "Types:Creature Spirit", "PT:2/2", "K:Flying");
        define("Soldier", "ManaCost:1 W", "Types:Creature Soldier", "PT:2/2");
        define("Brute", "ManaCost:3 G", "Types:Creature Beast", "PT:4/4");
        define("Guard", "ManaCost:1 W", "Types:Creature Soldier", "PT:1/1");
        define("Wall", "ManaCost:2 W", "Types:Creature Soldier", "PT:3/3");
    }

    static PrintWriter out;
    static int seed;

    // Runs one declaration with our permanents `mine` and theirs `theirs`.
    // Every permanent named in `attackers` is a candidate creature whose bit
    // in the attack mask follows its position in that list.
    static void run(String row, int ourLife, int theirLife, int lands, List<Card> mine, List<Card> theirs,
            Player p, Player q, Game game) {
        p.setLife(ourLife, null);
        q.setLife(theirLife, null);
        var field = new ArrayList<Card>(mine);
        var forests = new ArrayList<Card>();
        for (int i = 0; i < lands; i++) forests.add(LandReference.land(p, 4));
        field.addAll(forests);
        p.getZone(ZoneType.Battlefield).setCards(field);
        q.getZone(ZoneType.Battlefield).setCards(theirs);
        game.getAction().checkStaticAbilities();
        game.getPhaseHandler().devModeSet(PhaseType.COMBAT_DECLARE_ATTACKERS, p, false, 5);
        var combat = new Combat(p);
        game.getPhaseHandler().setCombat(combat);
        MyRandom.setRandom(new Random(seed));
        p.getController().declareAttackers(p, combat);
        var declared = new ArrayList<Card>(combat.getAttackers());
        for (Card a : declared) if (!a.attackVigilance()) a.setTapped(true);
        for (Card a : declared) {
            if (!CombatUtil.checkPropagandaEffects(game, a, combat, List.of())) combat.removeFromCombat(a);
        }
        int mask = 0, banded = 0;
        for (int i = 0; i < mine.size(); i++) {
            var c = mine.get(i);
            if (combat.isAttacking(c)) {
                mask |= 1 << i;
                if (combat.getBandOfAttacker(c).getAttackers().size() > 1) banded |= 1 << i;
            }
        }
        int paid = 0;
        for (Card f : forests) if (f.isTapped()) paid++;
        out.printf("%s %s %d %d %d %d%n", row, profile, seed, mask, paid, banded);
    }

    public static void main(String[] args) throws Exception {
        Localizer.getInstance().initialize("en-US", args[0] + "/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.BASIC_TYPES.add("Forest");
        AiProfileUtil.loadAllProfiles(args[0] + "/ai/");
        var empty = java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path = empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path, null, false), null, path, path, path,
            "LATEST_ART_ALL_EDITIONS", false, true);
        definitions();
        try (var writer = new PrintWriter(args[1])) {
            out = writer;
            for (String name : List.of("Default", "Cautious", "Reckless", "Experimental")) {
                profile = name;
                for (seed = 0; seed < 4; seed++) {
                    var entries = List.of(registered("A"), registered("B"));
                    var rules = new GameRules(GameType.Constructed);
                    var game = new Game(entries, rules, new Match(rules, entries, "AttackRules"));
                    var p = game.getPlayers().get(0);
                    var q = game.getPlayers().get(1);
                    // Attack taxes: Propaganda, Ghostly Prison, Sphere of Safety.
                    String[] taxes = {"Propaganda", "Ghostly Prison", "Sphere of Safety"};
                    String[] units = {"Bear", "Trampler", "Ghost"};
                    for (int kind = 0; kind < 3; kind++) for (int lands : new int[]{0, 1, 2, 3, 4, 6})
                    for (int set = 1; set < 8; set++) for (int guard = 0; guard < 3; guard++)
                    for (int life : new int[]{5, 20}) {
                        var mine = new ArrayList<Card>();
                        for (int i = 0; i < 3; i++) if ((set & 1 << i) != 0) mine.add(make(p, units[i], true));
                        var theirs = new ArrayList<Card>();
                        theirs.add(make(q, taxes[kind], true));
                        if (guard == 1) theirs.add(make(q, "Soldier", true));
                        if (guard == 2) theirs.add(make(q, "Wall", true));
                        run(String.format("tax %d %d %d %d %d", kind, lands, set, guard, life),
                            20, life, lands, mine, theirs, p, q, game);
                    }
                    // Attack limits: Silent Arbiter on either side, Crawlspace.
                    String[] sizes = {"Scout", "Bear", "Brute"};
                    for (int kind = 0; kind < 3; kind++) for (int set = 1; set < 8; set++)
                    for (int guard = 0; guard < 2; guard++) for (int life : new int[]{5, 20}) {
                        var mine = new ArrayList<Card>();
                        for (int i = 0; i < 3; i++) if ((set & 1 << i) != 0) mine.add(make(p, sizes[i], true));
                        var theirs = new ArrayList<Card>();
                        if (kind == 0) theirs.add(make(q, "Silent Arbiter", true));
                        if (kind == 1) theirs.add(make(q, "Crawlspace", true));
                        if (kind == 2) mine.add(make(p, "Silent Arbiter", false));
                        if (guard == 1) theirs.add(make(q, "Soldier", true));
                        run(String.format("limit %d %d %d %d", kind, set, guard, life),
                            20, life, 0, mine, theirs, p, q, game);
                    }
                    // Our exalted: Noble Hierarch, Sublime Archangel or both.
                    for (int source = 1; source < 4; source++) for (int ready = 0; ready < 2; ready++)
                    for (int n = 0; n <= 3; n++) for (int guard = 0; guard < 3; guard++)
                    for (int life : new int[]{4, 20}) {
                        var mine = new ArrayList<Card>();
                        for (int i = 0; i < n; i++) mine.add(make(p, "Scout", true));
                        if ((source & 1) != 0) mine.add(make(p, "Noble Hierarch", ready == 1));
                        if ((source & 2) != 0) mine.add(make(p, "Sublime Archangel", ready == 1));
                        var theirs = new ArrayList<Card>();
                        if (guard == 1) theirs.add(make(q, "Guard", true));
                        if (guard == 2) theirs.add(make(q, "Wall", true));
                        run(String.format("exalted %d %d %d %d %d", source, ready, n, guard, life),
                            20, life, 0, mine, theirs, p, q, game);
                    }
                    // Opposing exalted crack-back with Rafiq of the Many.
                    for (int opp = 0; opp < 3; opp++) for (int life : new int[]{6, 10, 14, 20})
                    for (int n = 1; n <= 3; n++) {
                        var mine = new ArrayList<Card>();
                        for (int i = 0; i < n; i++) mine.add(make(p, "Wisp", true));
                        var theirs = new ArrayList<Card>();
                        if (opp != 2) theirs.add(make(q, "Rafiq of the Many", true));
                        if (opp != 0) theirs.add(make(q, "Noble Hierarch", true));
                        run(String.format("crack %d %d %d", opp, life, n), life, 20, 0, mine, theirs, p, q, game);
                    }
                    // Banding.
                    for (int band = 0; band < 4; band++) for (int main = 0; main < 3; main++)
                    for (int guard = 0; guard < 3; guard++) for (int limit = 0; limit < 2; limit++) {
                        var mine = new ArrayList<Card>();
                        if (main == 1) mine.add(make(p, "Bear", true));
                        if (main == 2) mine.add(make(p, "Bird", true));
                        if (band != 2) mine.add(make(p, "Benalish Hero", true));
                        if (band == 1) mine.add(make(p, "Benalish Hero", true));
                        if (band >= 2) mine.add(make(p, "Shield Bearer", true));
                        var theirs = new ArrayList<Card>();
                        if (guard == 1) theirs.add(make(q, "Soldier", true));
                        if (guard == 2) theirs.add(make(q, "Wall", true));
                        if (limit == 1) theirs.add(make(q, "Crawlspace", true));
                        run(String.format("band %d %d %d %d", band, main, guard, limit), 20, 20, 0, mine, theirs, p, q, game);
                    }
                    // Banding against an opposing exalted crack-back: the
                    // creature kept home is never one of the attackers.
                    // Vigilant banders are always free to join a band.
                    for (int band = 0; band < 4; band++) for (int main = 1; main < 3; main++)
                    for (int opp = 0; opp < 2; opp++) for (int life : new int[]{6, 10, 20}) {
                        var mine = new ArrayList<Card>();
                        if (main == 1) mine.add(make(p, "Bear", true));
                        if (main == 2) mine.add(make(p, "Bird", true));
                        if (band != 2) mine.add(make(p, "Benalish Hero", true));
                        if (band == 1) mine.add(make(p, "Benalish Hero", true));
                        if (band >= 2) mine.add(make(p, "Vigil Hero", true));
                        var theirs = new ArrayList<Card>();
                        theirs.add(make(q, "Rafiq of the Many", true));
                        if (opp == 1) theirs.add(make(q, "Noble Hierarch", true));
                        theirs.add(make(q, "Crawlspace", true));
                        run(String.format("bandx %d %d %d %d", band, main, opp, life), life, 20, 0, mine, theirs, p, q, game);
                    }
                    // Tax payment order: sortAttackers declares creatures with
                    // an attack trigger first, and they are paid for first.
                    for (int set = 1; set < 8; set++) for (int lands : new int[]{2, 4})
                    for (int guard = 0; guard < 2; guard++) {
                        String[] order = {"Brute", "Herald", "Scout"};
                        var mine = new ArrayList<Card>();
                        for (int i = 0; i < 3; i++) if ((set & 1 << i) != 0) mine.add(make(p, order[i], true));
                        var theirs = new ArrayList<Card>();
                        theirs.add(make(q, "Propaganda", true));
                        if (guard == 1) theirs.add(make(q, "Guard", true));
                        run(String.format("order %d %d %d", set, lands, guard), 20, 20, lands, mine, theirs, p, q, game);
                    }
                }
            }
        }
    }
}
