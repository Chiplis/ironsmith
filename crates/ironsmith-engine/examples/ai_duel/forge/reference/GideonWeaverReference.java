// SPDX-License-Identifier: GPL-3.0-or-later
// SpecialCardAi.GideonBlackblade (PumpAi AILogic$ GideonBlackblade) and the
// SeriousDamage logic of FogAi (Spike Weaver). The cards are the real Forge
// scripts, renamed. Both run through AiController: Gideon through
// chooseSpellAbilityToPlay in our first main phase, Spike Weaver through
// canPlaySa and canPayCost while an opponent attacks us.
//
// G profile ours theirs -> chosen ability index (or pass) and target index
// among our creatures (-1 for none). ours: - none, 2 a 2/2, 25 a 2/2 and a
// 5/5 flier; theirs: - none, 3 a 3/3.
// W profile life power window -> 1 when the fog is activated. Starting life
// 20, one unblocked attacker with the given power, window A declare
// attackers and B declare blockers.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.card.CounterEnumType;
import forge.game.combat.Combat;
import forge.game.phase.PhaseType;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.nio.file.*;
import java.util.*;

public class GideonWeaverReference extends Reference {
    static String res;

    static Card forge(forge.game.player.Player p, String file, String name) throws Exception {
        var lines = new ArrayList<String>();
        for (String line : Files.readAllLines(Path.of(res, "cardsfolder", file))) {
            lines.add(line.startsWith("Name:") ? "Name:" + name : line);
        }
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines), "TST", CardRarity.Common), p);
    }

    static Game game() {
        var entries = List.of(registered("A"), registered("B"));
        var rules = new GameRules(GameType.Constructed);
        var game = new Game(entries, rules, new Match(rules, entries, "GideonWeaver"));
        game.setAge(GameStage.Play);
        for (var who : game.getPlayers()) who.getZone(ZoneType.Library).setCards(StrategyReference.creatures(who, 20));
        return game;
    }

    static void gideon(PrintWriter out, String ours, String theirs) throws Exception {
        var game = game();
        var p = game.getPlayers().get(0);
        var q = game.getPlayers().get(1);
        game.getPhaseHandler().devModeSet(PhaseType.MAIN1, p, false, 5);
        var blade = forge(p, "g/gideon_blackblade.txt", "Blade");
        blade.setCounters(CounterEnumType.LOYALTY, 4);
        var mine = new ArrayList<Card>();
        for (char c : ours.toCharArray()) {
            if (c == '2') mine.add(fixture(p, false, 2, 2, ""));
            if (c == '5') mine.add(fixture(p, false, 5, 5, "Flying"));
        }
        var field = new ArrayList<Card>(mine);
        field.add(blade);
        p.getZone(ZoneType.Battlefield).setCards(field);
        var enemy = new ArrayList<Card>();
        if (theirs.equals("3")) enemy.add(fixture(q, false, 3, 3, ""));
        q.getZone(ZoneType.Battlefield).setCards(enemy);
        for (Card c : field) c.setSickness(false);
        for (Card c : enemy) c.setSickness(false);
        game.getAction().checkStaticAbilities();
        MyRandom.setRandom(new Random(0));
        var plays = ((PlayerControllerAi) p.getController()).getAi().chooseSpellAbilityToPlay();
        String chosen = "pass";
        int target = -1;
        if (plays != null && !plays.isEmpty()) {
            var sa = plays.getFirst();
            if (sa.getHostCard() != blade) throw new AssertionError("only Blade has abilities");
            chosen = "" + blade.getSpellAbilities().stream().filter(a -> a.isActivatedAbility()).toList().indexOf(sa);
            var t = sa.getTargets().getFirstTargetedCard();
            target = t == null ? -1 : mine.indexOf(t);
        }
        out.printf("G %s %s %s %s %d%n", profile, ours, theirs, chosen, target);
    }

    static void weaver(PrintWriter out, int life, int power, char window) throws Exception {
        var game = game();
        var p = game.getPlayers().get(0);
        var q = game.getPlayers().get(1);
        var ph = game.getPhaseHandler();
        p.setLife(life, null);
        var weaver = forge(p, "s/spike_weaver.txt", "Weaver");
        weaver.setCounters(CounterEnumType.P1P1, 3);
        var field = new ArrayList<Card>(List.of(weaver));
        for (int i = 0; i < 2; i++) field.add(LandReference.land(p, 4));
        p.getZone(ZoneType.Battlefield).setCards(field);
        var attacker = fixture(q, false, power, power, "");
        q.getZone(ZoneType.Battlefield).setCards(List.of(attacker));
        for (Card c : field) c.setSickness(false);
        attacker.setSickness(false);
        game.getAction().checkStaticAbilities();
        ph.devModeSet(window == 'A' ? PhaseType.COMBAT_DECLARE_ATTACKERS : PhaseType.COMBAT_DECLARE_BLOCKERS, q, false, 7);
        var combat = new Combat(q);
        ph.setCombat(combat);
        combat.addAttacker(attacker, p);
        if (window == 'B') combat.setBlocked(attacker, false);
        var sa = weaver.getSpellAbilities().stream().filter(a -> a.getApi() == forge.game.ability.ApiType.Fog).findFirst().get();
        sa.setActivatingPlayer(p);
        MyRandom.setRandom(new Random(7));
        var ai = ((PlayerControllerAi) p.getController()).getAi();
        boolean use = ai.canPlaySa(sa) == AiPlayDecision.WillPlay && ComputerUtilCost.canPayCost(sa, p, false);
        out.printf("W %s %d %d %c %d%n", profile, life, power, window, use ? 1 : 0);
    }

    public static void main(String[] args) throws Exception {
        res = args[0];
        Localizer.getInstance().initialize("en-US", args[0] + "/languages/");
        Lang.createInstance("en-US");
        for (String type : LandReference.names) CardType.Constant.BASIC_TYPES.add(type);
        CardType.Constant.CREATURE_TYPES.addAll(List.of("Spike", "Human", "Soldier"));
        CardType.Constant.WALKER_TYPES.add("Gideon");
        AiProfileUtil.loadAllProfiles(args[0] + "/ai/");
        var empty = Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path = empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path, null, false), null, path, path, path, "LATEST_ART_ALL_EDITIONS", false, true);
        try (var out = new PrintWriter(args[1])) {
            for (String mode : List.of("Default", "Cautious", "Experimental", "Reckless")) {
                profile = mode;
                for (String ours : List.of("-", "2", "25")) {
                    for (String theirs : List.of("-", "3")) gideon(out, ours, theirs);
                }
                for (int life : new int[]{20, 12, 6}) {
                    for (int power : new int[]{3, 4, 5, 6}) {
                        for (char window : new char[]{'A', 'B'}) weaver(out, life, power, window);
                    }
                }
            }
        }
    }
}
