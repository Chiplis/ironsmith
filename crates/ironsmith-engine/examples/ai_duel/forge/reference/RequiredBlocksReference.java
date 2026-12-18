// SPDX-License-Identifier: GPL-3.0-or-later
// AiBlockController.makeRequiredBlocks with blockers that must block
// several attackers (getMustBlockCards) and can block more than one
// (canBlockMoreCreatures), against lure attackers.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.combat.Combat;
import forge.game.phase.PhaseType;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class RequiredBlocksReference extends Reference {
    static Card unit(forge.game.player.Player owner, int power, int toughness, String... keywords) {
        var lines = new ArrayList<>(List.of("Name:Unit", "ManaCost:3", "Types:Creature",
                "PT:" + power + "/" + toughness, "Oracle:Unit."));
        for (var k : keywords) if (!k.isEmpty()) lines.add("K:" + k);
        var card = Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines), "TST", CardRarity.Common), owner);
        card.setSickness(false);
        return card;
    }

    static int mask(Combat combat, Card attacker, List<Card> group) {
        int m = 0;
        for (var b : combat.getBlockers(attacker)) m |= 1 << group.indexOf(b);
        return m;
    }

    static final String LURE = "All creatures able to block CARDNAME do so.";

    public static void main(String[] args) throws Exception {
        Localizer.getInstance().initialize("en-US", args[0] + "/languages/");
        Lang.createInstance("en-US");
        AiProfileUtil.loadAllProfiles(args[0] + "/ai/");
        var empty = java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path = empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path, null, false), null, path, path, path, "LATEST_ART_ALL_EDITIONS", false, true);
        try (var out = new PrintWriter(args[1])) {
            for (String mode : List.of("Default", "Cautious")) {
                profile = mode;
                var entries = List.of(registered("A"), registered("B"));
                var rules = new GameRules(GameType.Constructed);
                var game = new Game(entries, rules, new Match(rules, entries, "RequiredBlocks"));
                var p = game.getPlayers().get(0);
                var q = game.getPlayers().get(1);
                // Attackers: a 3/3 and a 1/3 menace creature; a 2/2 of the
                // attacker's stays home. req: 0 lure on the 3/3, 1 must
                // block the 3/3, 2 must block the 3/3 and the creature at
                // home, 3 must block both attackers, 4 no requirement,
                // 5 must block only the second attacker, a 1/4 or 2/4
                // without menace here, 6 must block only the menace
                // attacker, 7 told twice (two timestamps) to block the 3/3.
                // kind: 0 plain 2/2, 1 can block an additional creature,
                // 2 can block any number, 3 can block two additional.
                // Two copies of the blocker share the requirements.
                for (int req = 0; req <= 7; req++) for (int kind = 0; kind <= 3; kind++)
                    for (int menace = 1; menace <= 2; menace++) {
                        var big = unit(p, 3, 3, req == 0 ? LURE : "");
                        var small = req == 5 ? unit(p, menace, 4) : unit(p, menace, 3, "Menace");
                        var home = unit(p, 2, 2);
                        var attackers = List.of(big, small);
                        var blockers = new ArrayList<Card>();
                        for (int n = 0; n < 2; n++) {
                            var blocker = unit(q, 2, 2);
                            long ts = game.getNextTimestamp();
                            if (kind == 1) blocker.addCanBlockAdditional(1, ts);
                            if (kind == 2) blocker.addCanBlockAny(ts);
                            if (kind == 3) blocker.addCanBlockAdditional(2, ts);
                            blockers.add(blocker);
                        }
                        p.getZone(ZoneType.Battlefield).setCards(List.of(big, small, home));
                        q.getZone(ZoneType.Battlefield).setCards(blockers);
                        q.setLife(20, null);
                        game.getPhaseHandler().devModeSet(PhaseType.COMBAT_DECLARE_BLOCKERS, p, false, 8);
                        var combat = new Combat(p);
                        game.getPhaseHandler().setCombat(combat);
                        for (var a : attackers) combat.addAttacker(a, q);
                        for (var blocker : blockers) {
                            if ((req >= 1 && req <= 3) || req == 7) blocker.addMustBlockCard(game.getNextTimestamp(), big);
                            if (req == 7) blocker.addMustBlockCard(game.getNextTimestamp(), big);
                            if (req == 5 || req == 6) blocker.addMustBlockCard(game.getNextTimestamp(), small);
                            if (req == 2) blocker.addMustBlockCard(game.getNextTimestamp(), home);
                            if (req == 3) blocker.addMustBlockCard(game.getNextTimestamp(), small);
                        }
                        MyRandom.setRandom(new Random(0));
                        q.getController().declareBlockers(q, combat);
                        var sb = new StringBuilder(String.format("%s %d %d %d", mode, req, kind, menace));
                        for (var a : attackers) sb.append(" ").append(mask(combat, a, blockers));
                        out.println(sb);
                    }
            }
        }
    }
}
