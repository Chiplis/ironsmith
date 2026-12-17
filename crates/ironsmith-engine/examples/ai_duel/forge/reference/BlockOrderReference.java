// SPDX-License-Identifier: GPL-3.0-or-later
// AiBlockController extra block passes (makeGangNonLethalBlocks,
// makeMultiChumpBlocks, removeUnpayableBlocks, makeRequiredBlocks),
// orderBlockers/orderAttackers and AiController.orderPlaySa.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.card.CardCollection;
import forge.game.combat.Combat;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.spellability.SpellAbility;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class BlockOrderReference extends Reference {
    static Card unit(Player owner, int power, int toughness, String... keywords) {
        var lines = new ArrayList<>(List.of("Name:Unit", "ManaCost:3", "Types:Creature",
                "PT:" + power + "/" + toughness, "Oracle:Unit."));
        for (var k : keywords) if (!k.isEmpty()) lines.add("K:" + k);
        var card = Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines), "TST", CardRarity.Common), owner);
        card.setSickness(false);
        return card;
    }

    static Card forest(Player owner) {
        var rules = CardRules.fromScript(List.of("Name:Forest", "ManaCost:no cost", "Types:Basic Land Forest", "Oracle:"));
        return Card.fromPaperCard(new PaperCard(rules, "TST", CardRarity.Common), owner);
    }

    static Card script(Player owner, String name, String type, List<String> extra) {
        var lines = new ArrayList<>(List.of("Name:" + name, "ManaCost:2", "Types:" + type));
        if (type.contains("Creature")) lines.add("PT:2/2");
        lines.addAll(extra);
        lines.add("Oracle:" + name + ".");
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines), "TST", CardRarity.Common), owner);
    }

    static final String UPKEEP = "T:Mode$ Phase | Phase$ Upkeep | ValidPlayer$ You | TriggerZones$ Battlefield | Execute$ Trig";

    // Trigger kinds, in the order the Rust test compiles them.
    static Card trigger(Player owner, int kind) {
        String optional = kind == 2 ? " | OptionalDecider$ You" : "";
        String effect = switch (kind) {
            case 0 -> "DB$ Draw | NumCards$ 1 | SubAbility$ DBDiscard";
            case 1 -> "DB$ Discard | Defined$ You | NumCards$ 1 | Mode$ TgtChoose";
            case 2 -> "DB$ Discard | Defined$ You | NumCards$ 1 | Mode$ TgtChoose | SubAbility$ DBDraw";
            case 4 -> "DB$ PutCounter | Defined$ Self | CounterType$ P1P1 | CounterNum$ 1";
            case 5 -> "DB$ PutCounterAll | ValidCards$ Creature.YouCtrl | CounterType$ P1P1 | CounterNum$ 1";
            case 6 -> "DB$ Token | TokenScript$ w_1_1_soldier | TokenOwner$ You";
            case 7 -> "DB$ Pump | Defined$ Self | NumAtt$ +1 | NumDef$ +1";
            case 8 -> "DB$ PumpAll | ValidCards$ Creature.YouCtrl | NumAtt$ +1 | NumDef$ +1";
            case 9 -> "DB$ GainLife | Defined$ You | LifeAmount$ 1";
            default -> "DB$ Draw | NumCards$ 1";
        };
        if (kind == 3) {
            return script(owner, "Kind3", "Creature", List.of("K:Evolve"));
        }
        var extra = new ArrayList<>(List.of(UPKEEP + optional + " | TriggerDescription$ Trigger.", "SVar:Trig:" + effect));
        extra.add("SVar:DBDiscard:DB$ Discard | Defined$ You | NumCards$ 1 | Mode$ TgtChoose");
        extra.add("SVar:DBDraw:DB$ Draw | NumCards$ 1");
        return script(owner, "Kind" + kind, "Creature", extra);
    }

    static int mask(Combat combat, Card attacker, List<Card> group) {
        int m = 0;
        for (var b : combat.getBlockers(attacker)) m |= 1 << group.indexOf(b);
        return m;
    }

    public static void main(String[] args) throws Exception {
        Localizer.getInstance().initialize("en-US", args[0] + "/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        CardType.Constant.BASIC_TYPES.add("Forest");
        AiProfileUtil.loadAllProfiles(args[0] + "/ai/");
        var empty = java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path = empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path, null, false), null, path, path, path, "LATEST_ART_ALL_EDITIONS", false, true);
        try (var out = new PrintWriter(args[1])) {
            for (String mode : List.of("Default", "Cautious", "Reckless", "Experimental")) {
                profile = mode;
                var entries = List.of(registered("A"), registered("B"));
                var rules = new GameRules(GameType.Constructed);
                var game = new Game(entries, rules, new Match(rules, entries, "BlockOrder"));
                var p = game.getPlayers().get(0);
                var q = game.getPlayers().get(1);
                // Each board: p's attackers, q's blockers, q's life, extra
                // permanents for p and q, seeded declaration.
                interface Board { void run(List<Card> attackers, List<Card> blockers, List<Card> mine, List<Card> theirs, int life, int seed, String row); }
                Board block = (attackers, blockers, mine, theirs, life, seed, row) -> {
                    var pb = new ArrayList<Card>(attackers);
                    pb.addAll(mine);
                    p.getZone(ZoneType.Battlefield).setCards(pb);
                    var qb = new ArrayList<Card>(blockers);
                    qb.addAll(theirs);
                    q.getZone(ZoneType.Battlefield).setCards(qb);
                    q.setLife(life, null);
                    game.getPhaseHandler().devModeSet(PhaseType.COMBAT_DECLARE_BLOCKERS, p, false, 8);
                    var combat = new Combat(p);
                    game.getPhaseHandler().setCombat(combat);
                    for (var a : attackers) combat.addAttacker(a, q);
                    MyRandom.setRandom(new Random(seed));
                    q.getController().declareBlockers(q, combat);
                    var sb = new StringBuilder(mode + " " + row);
                    for (var a : attackers) sb.append(" ").append(mask(combat, a, blockers));
                    out.println(sb);
                };
                for (int seed = 0; seed < 4; seed++) {
                    // makeGangNonLethalBlocks: a menace attacker and two
                    // 1/x blockers of toughness t1 <= t2.
                    for (int life : List.of(20, 4)) for (int a = 2; a <= 4; a++)
                        for (int t1 = 2; t1 <= 5; t1++) for (int t2 = t1; t2 <= 5; t2++) {
                            var attacker = unit(p, a, 3, "Menace");
                            block.run(List.of(attacker), List.of(unit(q, 1, t1), unit(q, 1, t2)), List.of(), List.of(), life, seed,
                                    String.format("menace %d %d %d %d %d", seed, life, a, t1, t2));
                        }
                    // makeMultiChumpBlocks: a menace attacker, optionally with
                    // trample, against k 1/1 chump blockers.
                    for (int life : List.of(2, 4, 6, 20)) for (int power : List.of(3, 5)) for (int trample = 0; trample <= 1; trample++)
                        for (int k = 1; k <= 3; k++) {
                            var attacker = unit(p, power, power, "Menace", trample == 1 ? "Trample" : "");
                            var group = new ArrayList<Card>();
                            for (int i = 0; i < k; i++) group.add(unit(q, 1, 1));
                            block.run(List.of(attacker), group, List.of(), List.of(), life, seed,
                                    String.format("chump %d %d %d %d %d", seed, life, power, trample, k));
                        }
                    // removeUnpayableBlocks: War Cadence after resolution,
                    // a block tax per blocker and m untapped Forests.
                    for (int tax = 1; tax <= 2; tax++) for (int m = 0; m <= 3; m++) for (int big = 3; big <= 4; big++) {
                        var cadence = script(p, "Cadence", "Enchantment", List.of(
                                "S:Mode$ CantBlockUnless | Cost$ " + tax + " | Description$ Creatures can't block unless their controller pays."));
                        var lands = new ArrayList<Card>();
                        for (int i = 0; i < m; i++) lands.add(forest(q));
                        block.run(List.of(unit(p, 2, 2), unit(p, 2, 2)), List.of(unit(q, 3, 3), unit(q, big, big)),
                                List.of(cadence), lands, 20, seed,
                                String.format("cadence %d %d %d %d", seed, tax, m, big));
                    }
                    // makeRequiredBlocks: an attacker with a lure requirement.
                    int[] sizes = {1, 2, 4};
                    for (int a : List.of(1, 3, 5)) for (int set = 1; set < 8; set++) {
                        var attacker = unit(p, a, a, "All creatures able to block CARDNAME do so.");
                        var group = new ArrayList<Card>();
                        for (int i = 0; i < 3; i++) if ((set >> i & 1) == 1) group.add(unit(q, sizes[i], sizes[i]));
                        block.run(List.of(attacker), group, List.of(), List.of(), 20, seed,
                                String.format("lure %d %d %d", seed, a, set));
                    }
                }
            }
            profile = "Default";
            var entries = List.of(registered("A"), registered("B"));
            var rules = new GameRules(GameType.Constructed);
            var game = new Game(entries, rules, new Match(rules, entries, "Order"));
            var p = game.getPlayers().get(0);
            var q = game.getPlayers().get(1);
            game.getPhaseHandler().devModeSet(PhaseType.COMBAT_DAMAGE, p, false, 8);
            // orderBlockers / orderAttackers with three creatures drawn
            // from a pool of differing evaluations.
            String[][] pool = {{"2", "2", ""}, {"3", "3", ""}, {"1", "1", ""}, {"1", "1", "Flying"}, {"0", "4", ""}, {"2", "2", "Indestructible"}};
            for (int kw = 0; kw < 2; kw++) for (int power = 1; power <= 7; power++)
                for (int i = 0; i < pool.length; i++) for (int j = 0; j < pool.length; j++) for (int k = 0; k < pool.length; k++) {
                    if (i == j || j == k || i == k) continue;
                    var attacker = unit(p, power, power, kw == 1 ? "Deathtouch" : "");
                    var group = new CardCollection();
                    for (int n : new int[]{i, j, k})
                        group.add(unit(q, Integer.parseInt(pool[n][0]), Integer.parseInt(pool[n][1]), pool[n][2]));
                    var original = new ArrayList<Card>(group);
                    p.getZone(ZoneType.Battlefield).setCards(List.of(attacker));
                    q.getZone(ZoneType.Battlefield).setCards(original);
                    var sb = new StringBuilder(String.format("blockers %d %d %d %d %d", kw, power, i, j, k));
                    for (var c : AiBlockController.orderBlockers(attacker, group)) sb.append(" ").append(original.indexOf(c));
                    out.println(sb);
                    if (kw == 1) continue;
                    var blocker = unit(q, power, power);
                    var attackers = new CardCollection();
                    for (int n : new int[]{i, j, k})
                        attackers.add(unit(p, Integer.parseInt(pool[n][0]), Integer.parseInt(pool[n][1]), pool[n][2]));
                    var before = new ArrayList<Card>(attackers);
                    p.getZone(ZoneType.Battlefield).setCards(before);
                    q.getZone(ZoneType.Battlefield).setCards(List.of(blocker));
                    sb = new StringBuilder(String.format("attackers %d %d %d %d", power, i, j, k));
                    for (var c : AiBlockController.orderAttackers(blocker, attackers)) sb.append(" ").append(before.indexOf(c));
                    out.println(sb);
                }
            // AiController.orderPlaySa: subsets of 2-4 trigger kinds in
            // ascending or descending order, with three hands.
            game.getPhaseHandler().devModeSet(PhaseType.UPKEEP, p, false, 8);
            var ai = ((PlayerControllerAi) p.getController()).getAi();
            var hands = List.of(List.<Card>of(), List.of(unit(p, 2, 2)),
                    List.of(script(p, "Keep", "Sorcery", List.of("SVar:DiscardMe:3"))));
            for (int set = 0; set < 1024; set++) {
                int size = Integer.bitCount(set);
                if (size < 2 || size > 4) continue;
                for (int hand = 0; hand < hands.size(); hand++) for (int reverse = 0; reverse <= 1; reverse++) {
                    p.getZone(ZoneType.Hand).setCards(hands.get(hand));
                    var kinds = new ArrayList<Integer>();
                    for (int i = 0; i < 10; i++) if ((set >> i & 1) == 1) kinds.add(i);
                    if (reverse == 1) Collections.reverse(kinds);
                    var sas = new ArrayList<SpellAbility>();
                    var cards = new ArrayList<Card>();
                    for (int kind : kinds) {
                        var card = trigger(p, kind);
                        cards.add(card);
                        var trig = card.getTriggers().iterator().next();
                        var sa = trig.ensureAbility();
                        if (sa == null) throw new AssertionError("kind " + kind);
                        sa.setActivatingPlayer(p);
                        if (trig.hasParam("OptionalDecider")) sa.setOptionalTrigger(true);
                        if ((kind == 3) != sa.isKeyword(forge.game.keyword.Keyword.EVOLVE)) throw new AssertionError("evolve " + kind);
                        sas.add(sa);
                    }
                    p.getZone(ZoneType.Battlefield).setCards(cards);
                    var sb = new StringBuilder(String.format("triggers %d %d %d", set, hand, reverse));
                    for (var sa : ai.orderPlaySa(new ArrayList<>(sas))) sb.append(" ").append(kinds.get(sas.indexOf(sa)));
                    out.println(sb);
                }
            }
        }
    }
}
