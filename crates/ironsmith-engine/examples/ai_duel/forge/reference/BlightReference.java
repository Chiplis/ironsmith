// SPDX-License-Identifier: GPL-3.0-or-later
// BlightAi on synthetic boards, in all four profiles.
//
// T rows: canPlayWithTargeting for "target opponent blights N" as an
// optional activated ability (canPlayWithSubs) and as a mandatory trigger
// (doTrigger), in a duel and in a three-player game. Each row records the
// decision and the targeted opponent (q or r).
//
// C rows: chooseSingleCard for the blighting player's own creature, with
// BlightEffect's options (creatures that can receive -1/-1 counters).
// The same choice is recorded for "blight N" (You) and for a targeted
// opponent that blights (Opp); the Rust test drives both prompts.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.ability.AbilityFactory;
import forge.game.card.*;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class BlightReference extends Reference {
    static Card synthetic(Player p, String... lines) {
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of(lines)), "TST", CardRarity.Common), p);
    }

    // 1-4 vanilla n/n, K a 1/1 that can't have counters put on it,
    // U a 1/1 with undying, A a 3/3 with undying, B a 2/2 with undying and
    // one +1/+1 counter, C a 1/1 with undying and two +1/+1 counters.
    static Card creature(Player p, char k) {
        var lines = new ArrayList<>(List.of("Name:Probe " + k, "ManaCost:3", "Types:Creature Beast"));
        int counters = 0;
        switch (k) {
            case '1', '2', '3', '4' -> lines.add("PT:" + k + "/" + k);
            case 'K' -> lines.addAll(List.of("PT:1/1",
                "S:Mode$ CantPutCounter | ValidCard$ Card.Self+inZoneBattlefield | Description$ CARDNAME can't have counters put on it."));
            case 'U' -> lines.addAll(List.of("PT:1/1", "K:Undying"));
            case 'A' -> lines.addAll(List.of("PT:3/3", "K:Undying"));
            case 'B' -> { lines.addAll(List.of("PT:2/2", "K:Undying")); counters = 1; }
            case 'C' -> { lines.addAll(List.of("PT:1/1", "K:Undying")); counters = 2; }
            default -> throw new AssertionError(k);
        }
        lines.add("Oracle:");
        var c = synthetic(p, lines.toArray(new String[0]));
        if (counters > 0) c.setCounters(CounterEnumType.P1P1, counters);
        c.setSickness(false);
        return c;
    }

    static List<Card> board(Player p, String group) {
        var cards = new ArrayList<Card>();
        for (char k : group.toCharArray()) if (k != '-') cards.add(creature(p, k));
        return cards;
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
        var boards = List.of("-", "1", "2", "3", "K", "K2", "U2", "13", "2K");
        try (var out = new PrintWriter(args[1])) {
            for (String mode : List.of("Default", "Cautious", "Reckless", "Experimental")) {
                profile = mode;
                for (int seats = 2; seats <= 3; seats++)
                for (String a : boards)
                for (String b : seats == 2 ? List.of("-") : boards)
                for (int amount = 1; amount <= 2; amount++)
                for (String kind : List.of("Activated", "Trigger")) {
                    var entries = new ArrayList<>(List.of(registered("A"), registered("B")));
                    if (seats == 3) entries.add(registered("C"));
                    var rules = new GameRules(GameType.Constructed);
                    var game = new Game(entries, rules, new Match(rules, entries, "Blight"));
                    game.setAge(GameStage.Play);
                    var p = game.getPlayers().get(0);
                    var q = game.getPlayers().get(1);
                    var r = seats == 3 ? game.getPlayers().get(2) : null;
                    game.getPhaseHandler().devModeSet(PhaseType.MAIN1, p, false, 7);
                    var host = synthetic(p, "Name:Probe Host", "ManaCost:3", "Types:Creature Beast", "PT:0/4", "Oracle:");
                    host.setSickness(false);
                    p.getZone(ZoneType.Battlefield).setCards(List.of(host));
                    q.getZone(ZoneType.Battlefield).setCards(board(q, a));
                    if (r != null) r.getZone(ZoneType.Battlefield).setCards(board(r, b));
                    var sa = AbilityFactory.getAbility((kind.equals("Trigger") ? "DB$ Blight" : "AB$ Blight | Cost$ 1")
                        + " | ValidTgts$ Opponent | Num$ " + amount + " | SpellDescription$ Probe.", host);
                    sa.setActivatingPlayer(p);
                    MyRandom.setRandom(new Random(7));
                    boolean play = kind.equals("Trigger")
                        ? SpellApiToAi.Converter.get(sa).doTrigger(p, sa, true)
                        : SpellApiToAi.Converter.get(sa).canPlayWithSubs(p, sa).willingToPlay();
                    var t = sa.getTargets().getFirstTargetedPlayer();
                    String target = !play ? "-" : t == q ? "q" : t == r && r != null ? "r" : "?";
                    out.printf("T %s %d %s %s %d %s %s%n", mode, seats, a, b, amount, kind, target);
                }
                String mine = "ABC14K";
                for (String who : List.of("You", "Opp"))
                for (int mask = 1; mask < 1 << mine.length(); mask++)
                for (int amount = 1; amount <= 3; amount++) {
                    var entries = List.of(registered("A"), registered("B"));
                    var rules = new GameRules(GameType.Constructed);
                    var game = new Game(entries, rules, new Match(rules, entries, "Blight"));
                    game.setAge(GameStage.Play);
                    var p = game.getPlayers().get(0);
                    var q = game.getPlayers().get(1);
                    game.getPhaseHandler().devModeSet(PhaseType.MAIN1, p, false, 7);
                    var group = new StringBuilder();
                    for (int i = 0; i < mine.length(); i++) if ((mask >> i & 1) != 0) group.append(mine.charAt(i));
                    var blighter = who.equals("You") ? p : q;
                    var host = synthetic(p, "Name:Probe Host", "ManaCost:3", "Types:Sorcery", "Oracle:");
                    p.getZone(ZoneType.Hand).setCards(List.of(host));
                    var cards = board(blighter, group.toString());
                    blighter.getZone(ZoneType.Battlefield).setCards(cards);
                    var sa = AbilityFactory.getAbility("SP$ Blight | Cost$ 1 | "
                        + (who.equals("You") ? "Defined$ You" : "ValidTgts$ Opponent")
                        + " | Num$ " + amount + " | SpellDescription$ Probe.", host);
                    sa.setActivatingPlayer(p);
                    var options = blighter.getCreaturesInPlay().filter(CardPredicates.canReceiveCounters(CounterEnumType.M1M1));
                    MyRandom.setRandom(new Random(7));
                    Card chosen = options.isEmpty() ? null
                        : SpellApiToAi.Converter.get(sa).chooseSingleEntity(blighter, sa, options, false, blighter, Map.of());
                    String answer = chosen == null ? "-" : String.valueOf(group.charAt(cards.indexOf(chosen)));
                    out.printf("C %s %s %s %d %s%n", mode, who, group, amount, answer);
                }
            }
        }
    }
}
