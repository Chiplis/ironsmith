// SPDX-License-Identifier: GPL-3.0-or-later
// Effective attackers with attack triggers and attack-hazard cards. Each row
// is a fresh game that runs AiController.declareAttackers once, so attack
// triggers, AiCardMemory and the random rolls never carry over between rows.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.card.CounterEnumType;
import forge.game.combat.Combat;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.nio.file.*;
import java.util.*;
import java.util.concurrent.*;
import java.util.concurrent.atomic.AtomicInteger;

public class AttackTriggerReference extends Reference {
    static final Map<String, CardRules> scripts = new HashMap<>();

    static void script(String res, String file) throws Exception {
        var rules = CardRules.fromScript(Files.readAllLines(Path.of(res, "cardsfolder", file + ".txt")));
        scripts.put(rules.getName(), rules);
    }

    static void define(String name, String... lines) {
        var all = new ArrayList<String>();
        all.add("Name:" + name);
        all.addAll(List.of(lines));
        all.add("Oracle:" + name);
        scripts.put(name, CardRules.fromScript(all));
    }

    static Card make(Player p, String name) {
        var card = Card.fromPaperCard(new PaperCard(scripts.get(name), "TST", CardRarity.Common), p);
        card.setSickness(false);
        return card;
    }

    // Our candidate attackers for each set. A name with a leading + is a
    // permanent of ours that isn't a candidate.
    static final String[][] SETS = {
        {"Hero of Bladehold"},
        {"Ulamog's Crusher"},
        {"Goblin Rabblemaster", "Bear"},
        {"Thopter Keeper"},
        {"Thopter Keeper", "Bear"},
        {"Wall", "Bear"},
        {"Hero of Bladehold", "Bear", "Bear"},
        {"Hero of Bladehold", "Wall"},
        {"Watchful Keeper"},
        {"Watchful Keeper", "Bear"},
        {"Wall", "+Gated Banner"},
        {"Scholar"},
    };

    // declareAttackers adds forced attackers from parallel futures of the
    // common pool, which races in Combat.addAttacker. The pool gets a single
    // worker that also runs the rows, so its joins execute those futures one
    // at a time.
    public static class OneWorker implements ForkJoinPool.ForkJoinWorkerThreadFactory {
        static final AtomicInteger made = new AtomicInteger();

        @Override
        public ForkJoinWorkerThread newThread(ForkJoinPool pool) {
            return made.getAndIncrement() == 0 ? new ForkJoinWorkerThread(null, pool, true) {} : null;
        }
    }

    public static void main(String[] args) throws Exception {
        System.setProperty("java.util.concurrent.ForkJoinPool.common.threadFactory", "AttackTriggerReference$OneWorker");
        ForkJoinPool.commonPool().submit(() -> {
            run(args);
            return null;
        }).get();
        // The factory refuses every later request for another worker.
        if (OneWorker.made.get() == 0) throw new AssertionError("The common pool ignored OneWorker");
    }

    static void run(String[] args) throws Exception {
        Localizer.getInstance().initialize("en-US", args[0] + "/languages/");
        Lang.createInstance("en-US");
        AiProfileUtil.loadAllProfiles(args[0] + "/ai/");
        var empty = Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path = empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path, null, false), null, path, path, path,
            "LATEST_ART_ALL_EDITIONS", false, true);
        for (String file : List.of("h/hero_of_bladehold", "u/ulamogs_crusher", "g/goblin_rabblemaster",
                "l/lightmine_field", "r/revenge_of_ravens", "s/season_of_the_witch",
                "d/darien_king_of_kjeldor", "r/rabble_rousing", "b/beastmaster_ascension")) {
            script(args[0], file);
        }
        define("Thopter Keeper", "ManaCost:2 U", "Types:Creature Human Artificer", "PT:0/3",
            "T:Mode$ Attacks | ValidCard$ Card.Self | Execute$ TrigToken | TriggerDescription$ Token.",
            "SVar:TrigToken:DB$ Token | TokenScript$ c_1_1_a_thopter_flying",
            "SVar:HasAttackEffect:TRUE");
        // A trigger present only while we control a creature with power 2 or
        // greater (IsPresent$; this harness loads no subtype lists), one
        // behind a life total condition (CheckSVar$), and a scripted
        // HasAttackEffect hint on an attack trigger that only draws.
        define("Watchful Keeper", "ManaCost:2 U", "Types:Creature Human Artificer", "PT:0/3",
            "T:Mode$ Attacks | ValidCard$ Card.Self | IsPresent$ Creature.powerGE2+YouCtrl | Execute$ TrigToken | TriggerDescription$ Token.",
            "SVar:TrigToken:DB$ Token | TokenScript$ c_1_1_a_thopter_flying");
        define("Gated Banner", "ManaCost:2 U", "Types:Enchantment",
            "T:Mode$ Attacks | ValidCard$ Creature.YouCtrl | TriggerZones$ Battlefield | CheckSVar$ X | SVarCompare$ GE15 | Execute$ TrigToken | TriggerDescription$ Token.",
            "SVar:TrigToken:DB$ Token | TokenScript$ c_1_1_a_thopter_flying",
            "SVar:X:Count$YourLifeTotal");
        define("Scholar", "ManaCost:2 U", "Types:Creature Human Wizard", "PT:1/3",
            "T:Mode$ Attacks | ValidCard$ Card.Self | Execute$ TrigDraw | TriggerDescription$ Draw.",
            "SVar:TrigDraw:DB$ Draw | NumCards$ 1",
            "SVar:HasAttackEffect:TRUE");
        define("Wall", "ManaCost:1 W", "Types:Creature Human Soldier", "PT:0/3");
        define("Bear", "ManaCost:1 G", "Types:Creature Bear", "PT:2/2");
        define("Soldier", "ManaCost:1 W", "Types:Creature Soldier", "PT:2/2");
        try (var out = new PrintWriter(args[1])) {
            for (String name : List.of("Default", "Cautious", "Reckless", "Experimental")) {
                profile = name;
                for (int seed = 0; seed < 4; seed++)
                for (int set = 0; set < SETS.length; set++)
                for (int hazard = 0; hazard < 7; hazard++)
                for (int guards = 0; guards <= 3; guards++)
                for (int life : new int[]{3, 10, 20}) {
                    var entries = List.of(registered("A"), registered("B"));
                    var rules = new GameRules(GameType.Constructed);
                    var game = new Game(entries, rules, new Match(rules, entries, "AttackTrigger"));
                    game.setAge(GameStage.Play);
                    var p = game.getPlayers().get(0);
                    var q = game.getPlayers().get(1);
                    p.setLife(life, null);
                    q.setLife(life, null);
                    var mine = new ArrayList<Card>();
                    var field = new ArrayList<Card>();
                    for (String unit : SETS[set]) {
                        if (unit.startsWith("+")) field.add(make(p, unit.substring(1)));
                        else mine.add(make(p, unit));
                    }
                    field.addAll(0, mine);
                    var theirs = new ArrayList<Card>();
                    switch (hazard) {
                        case 1 -> theirs.add(make(q, "Lightmine Field"));
                        case 2 -> theirs.add(make(q, "Revenge of Ravens"));
                        case 3 -> theirs.add(make(q, "Season of the Witch"));
                        case 4 -> theirs.add(make(q, "Darien, King of Kjeldor"));
                        case 5 -> {
                            theirs.add(make(q, "Darien, King of Kjeldor"));
                            field.add(make(p, "Rabble Rousing"));
                        }
                        case 6 -> {
                            var ascension = make(p, "Beastmaster Ascension");
                            ascension.setCounters(CounterEnumType.QUEST, 5);
                            field.add(ascension);
                        }
                        default -> {}
                    }
                    for (int i = 0; i < guards; i++) theirs.add(make(q, "Soldier"));
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    q.getZone(ZoneType.Battlefield).setCards(theirs);
                    game.getAction().checkStaticAbilities();
                    game.getPhaseHandler().devModeSet(PhaseType.COMBAT_DECLARE_ATTACKERS, p, false, 5);
                    var combat = new Combat(p);
                    game.getPhaseHandler().setCombat(combat);
                    MyRandom.setRandom(new Random(seed));
                    p.getController().declareAttackers(p, combat);
                    int mask = 0;
                    for (int i = 0; i < mine.size(); i++) if (combat.isAttacking(mine.get(i))) mask |= 1 << i;
                    out.printf("%s %d %d %d %d %d %d%n", profile, seed, set, hazard, guards, life, mask);
                }
            }
        }
    }
}
