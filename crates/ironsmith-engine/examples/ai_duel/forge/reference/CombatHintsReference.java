// SPDX-License-Identifier: GPL-3.0-or-later
// The combat-effect hints of Forge's card scripts. A rows run
// AiController.declareAttackers for a 3/3 attacker against 2/4 blockers,
// where the attacker or a blocker carries HasCombatEffect, HasBlockEffect,
// HasAttackEffect Blocked, afflict or lifelink (SpellAbilityFactors). L rows
// record Fireslinger's DealDamage decision (DamageAiBase.avoidTargetP) with
// a LikeLifeLink Aura attached. E rows record CreatureEvaluator values of
// the creatures that carry SacrificeEndCombat and of comparable creatures.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.ability.ApiType;
import forge.game.card.Card;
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

public class CombatHintsReference extends Reference {
    static final Map<String, CardRules> scripts = new HashMap<>();
    static String res;

    static void script(String file) throws Exception {
        var lines = new ArrayList<String>();
        for (var line : Files.readAllLines(Path.of(res, "cardsfolder", file + ".txt"))) {
            if (line.equals("ALTERNATE")) break;
            if (!line.isBlank() && !line.startsWith("AlternateMode")) lines.add(line);
        }
        var rules = CardRules.fromScript(lines);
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

    static final String[] ATTACKERS = {
        "Plain Attacker", "Enraged Attacker", "Afflicted Attacker", "Blocked Attacker", "Striking Attacker",
    };

    static final String[][] BLOCKERS = {
        {"Plain Blocker"},
        {"Watchful Blocker"},
        {"Enraged Blocker"},
        {"Lifelink Blocker"},
        {"Lifelink Chump", "Watchful Blocker"},
        {"Lifelink Chump", "Plain Blocker"},
        {"Lifelink Chump", "Enraged Blocker"},
        {"Lifelink Chump", "Low Plain"},
        {"Lifelink Chump", "Low Watchful"},
        {"Lifelink Chump", "Low Enraged"},
        {"Lifelink Chump", "Low Lifelink"},
    };

    static final String[] EVALUATED = {
        "Mardu Blazebringer", "Runaway Carriage", "Stoic Ephemera", "Fog Elemental", "Crumbling Colossus",
        "Keldon Battlewagon", "Ogre", "Walled Ogre",
    };

    // declareAttackers adds forced attackers from parallel futures of the
    // common pool. As in AttackTriggerReference, one worker runs everything.
    public static class OneWorker implements ForkJoinPool.ForkJoinWorkerThreadFactory {
        static final AtomicInteger made = new AtomicInteger();

        @Override
        public ForkJoinWorkerThread newThread(ForkJoinPool pool) {
            return made.getAndIncrement() == 0 ? new ForkJoinWorkerThread(null, pool, true) {} : null;
        }
    }

    public static void main(String[] args) throws Exception {
        System.setProperty("java.util.concurrent.ForkJoinPool.common.threadFactory", "CombatHintsReference$OneWorker");
        ForkJoinPool.commonPool().submit(() -> {
            run(args);
            return null;
        }).get();
        if (OneWorker.made.get() == 0) throw new AssertionError("The common pool ignored OneWorker");
    }

    static void run(String[] args) throws Exception {
        res = args[0];
        DamageReference.res = args[0];
        Localizer.getInstance().initialize("en-US", args[0] + "/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        for (String t : List.of("Plains", "Island", "Swamp", "Mountain", "Forest")) CardType.Constant.BASIC_TYPES.add(t);
        for (String t : List.of("Wolf", "Human", "Wizard")) CardType.Constant.CREATURE_TYPES.add(t);
        AiProfileUtil.loadAllProfiles(args[0] + "/ai/");
        var empty = Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path = empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path, null, false), null, path, path, path,
            "LATEST_ART_ALL_EDITIONS", false, true);
        for (String file : List.of("m/mardu_blazebringer", "r/runaway_carriage", "s/stoic_ephemera",
                "f/fog_elemental", "c/crumbling_colossus", "k/keldon_battlewagon")) {
            script(file);
        }
        define("Plain Attacker", "ManaCost:2 R", "Types:Creature Ogre", "PT:3/3");
        define("Enraged Attacker", "ManaCost:2 R", "Types:Creature Dinosaur", "PT:3/3",
            "T:Mode$ DamageDoneOnce | ValidTarget$ Card.Self | TriggerZones$ Battlefield | Execute$ TrigToken | TriggerDescription$ Enrage.",
            "SVar:TrigToken:DB$ Token | TokenScript$ c_1_1_a_thopter_flying",
            "SVar:HasCombatEffect:TRUE");
        define("Afflicted Attacker", "ManaCost:2 R", "Types:Creature Ogre", "PT:3/3", "K:Afflict:2");
        define("Blocked Attacker", "ManaCost:2 R", "Types:Creature Ogre", "PT:3/3",
            "T:Mode$ AttackerBlocked | ValidCard$ Card.Self | Execute$ TrigDamage | TriggerDescription$ Blocked.",
            "SVar:TrigDamage:DB$ DealDamage | Defined$ DefendingPlayer | NumDmg$ 1",
            "SVar:HasAttackEffect:Blocked");
        define("Striking Attacker", "ManaCost:2 R", "Types:Creature Ogre", "PT:3/3",
            "T:Mode$ DamageDone | ValidSource$ Card.Self | ValidTarget$ Creature | CombatDamage$ True | Execute$ TrigDraw | TriggerZones$ Battlefield | TriggerDescription$ Strike.",
            "SVar:TrigDraw:DB$ Draw | NumCards$ 1",
            "SVar:HasCombatEffect:TRUE");
        define("Plain Blocker", "ManaCost:2 W", "Types:Creature Wall", "PT:2/4");
        define("Watchful Blocker", "ManaCost:2 W", "Types:Creature Wall", "PT:2/4",
            "T:Mode$ Blocks | ValidCard$ Card.Self | Execute$ TrigGain | TriggerDescription$ Blocks.",
            "SVar:TrigGain:DB$ GainLife | LifeAmount$ 2",
            "SVar:HasBlockEffect:TRUE");
        define("Enraged Blocker", "ManaCost:2 W", "Types:Creature Wall", "PT:2/4",
            "T:Mode$ DamageDoneOnce | ValidTarget$ Card.Self | TriggerZones$ Battlefield | Execute$ TrigToken | TriggerDescription$ Enrage.",
            "SVar:TrigToken:DB$ Token | TokenScript$ c_1_1_a_thopter_flying",
            "SVar:HasCombatEffect:TRUE");
        define("Lifelink Blocker", "ManaCost:2 W", "Types:Creature Wall", "PT:2/4", "K:Lifelink");
        // 1/4 blockers whose power together with the chump's stays below
        // the attacker's toughness (attackerWillDie is false).
        define("Low Plain", "ManaCost:2 W", "Types:Creature Wall", "PT:1/4");
        define("Low Watchful", "ManaCost:2 W", "Types:Creature Wall", "PT:1/4",
            "T:Mode$ Blocks | ValidCard$ Card.Self | Execute$ TrigGain | TriggerDescription$ Blocks.",
            "SVar:TrigGain:DB$ GainLife | LifeAmount$ 2",
            "SVar:HasBlockEffect:TRUE");
        define("Low Enraged", "ManaCost:2 W", "Types:Creature Wall", "PT:1/4",
            "T:Mode$ DamageDoneOnce | ValidTarget$ Card.Self | TriggerZones$ Battlefield | Execute$ TrigToken | TriggerDescription$ Enrage.",
            "SVar:TrigToken:DB$ Token | TokenScript$ c_1_1_a_thopter_flying",
            "SVar:HasCombatEffect:TRUE");
        define("Low Lifelink", "ManaCost:2 W", "Types:Creature Wall", "PT:1/4", "K:Lifelink");
        define("Lifelink Chump", "ManaCost:W", "Types:Creature Soldier", "PT:1/1", "K:Lifelink");
        define("Ogre", "ManaCost:2 R", "Types:Creature Ogre Warrior", "PT:4/4");
        define("Walled Ogre", "ManaCost:2 R", "Types:Creature Ogre Warrior", "PT:4/4", "K:Defender",
            "T:Mode$ Blocks | ValidCard$ Card.Self | Execute$ DelTrig | TriggerDescription$ Sac.",
            "SVar:DelTrig:DB$ DelayedTrigger | Mode$ Phase | Phase$ EndCombat | ValidPlayer$ Player | Execute$ TrigSacrifice | TriggerDescription$ Sac.",
            "SVar:TrigSacrifice:DB$ SacrificeAll | Defined$ Self | Controller$ You",
            "SVar:SacrificeEndCombat:True");
        try (var out = new PrintWriter(args[1])) {
            for (String name : List.of("Default", "Cautious", "Reckless", "Experimental")) {
                profile = name;
                for (int attacker = 0; attacker < ATTACKERS.length; attacker++)
                for (int set = 0; set < BLOCKERS.length; set++)
                for (int life : new int[]{8, 20}) {
                    var entries = List.of(registered("A"), registered("B"));
                    var rules = new GameRules(GameType.Constructed);
                    var game = new Game(entries, rules, new Match(rules, entries, "CombatHints"));
                    game.setAge(GameStage.Play);
                    var p = game.getPlayers().get(0);
                    var q = game.getPlayers().get(1);
                    q.setLife(life, null);
                    var mine = make(p, ATTACKERS[attacker]);
                    p.getZone(ZoneType.Battlefield).setCards(List.of(mine));
                    var theirs = new ArrayList<Card>();
                    for (String unit : BLOCKERS[set]) theirs.add(make(q, unit));
                    q.getZone(ZoneType.Battlefield).setCards(theirs);
                    game.getAction().checkStaticAbilities();
                    game.getPhaseHandler().devModeSet(PhaseType.COMBAT_DECLARE_ATTACKERS, p, false, 5);
                    var combat = new Combat(p);
                    game.getPhaseHandler().setCombat(combat);
                    MyRandom.setRandom(new Random(0));
                    p.getController().declareAttackers(p, combat);
                    out.printf("%s A %d %d %d %d%n", profile, attacker, set, life, combat.isAttacking(mine) ? 1 : 0);
                }
                // LikeLifeLink: 0 no Aura, 1 Spirit Link on Fireslinger, 2
                // Spirit Link on another creature of ours, 3 Armadillo Cloak
                // on Fireslinger, 4 an opponent's Spirit Link on Fireslinger.
                for (int aura = 0; aura < 5; aura++)
                for (int mineLife : new int[]{3, 10, 20})
                for (int life : new int[]{3, 10, 20})
                for (int window = 0; window < 4; window++) {
                    DamageLogicReference.start(window);
                    var p = DamageLogicReference.p;
                    var q = DamageLogicReference.q;
                    var host = DamageLogicReference.load(p, "fireslinger");
                    host.setSickness(false);
                    var field = new ArrayList<Card>(DamageLogicReference.lands(p, "WWRRR"));
                    field.add(host);
                    var wolf = DamageLogicReference.creature(p, "Wolf", "Wolf", 2, 2);
                    field.add(wolf);
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    p.getZone(ZoneType.Hand).setCards(DamageLogicReference.lands(p, "RRR"));
                    DamageLogicReference.threats("-");
                    if (aura > 0) {
                        var owner = aura == 4 ? q : p;
                        var card = DamageLogicReference.load(owner, aura == 3 ? "armadillo_cloak" : "spirit_link");
                        owner.getZone(ZoneType.Battlefield).add(card);
                        card.attachToEntity(aura == 2 ? wolf : host, null, true);
                    }
                    p.setLife(mineLife, null);
                    q.setLife(life, null);
                    out.printf("%s L %d %d %d %d ", profile, aura, mineLife, life, window);
                    DamageLogicReference.decide(out, DamageLogicReference.ability(host, ApiType.DealDamage), 0);
                }
            }
            profile = "Default";
            var entries = List.of(registered("A"), registered("B"));
            var rules = new GameRules(GameType.Constructed);
            var game = new Game(entries, rules, new Match(rules, entries, "CombatHints"));
            game.setAge(GameStage.Play);
            var p = game.getPlayers().get(0);
            for (int i = 0; i < EVALUATED.length; i++) {
                var c = make(p, EVALUATED[i]);
                p.getZone(ZoneType.Battlefield).setCards(List.of(c));
                game.getAction().checkStaticAbilities();
                out.printf("Default E %d %d%n", i, ComputerUtilCard.evaluateCreature(c));
            }
        }
    }
}
