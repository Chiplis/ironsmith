// SPDX-License-Identifier: GPL-3.0-or-later
// Run against Forge's real AI classes. Synthetic single-face cards avoid
// initializing the card database or importing any card scripts.
import forge.ai.*;
import forge.card.CardRules;
import forge.card.CardType;
import forge.card.mana.ManaCost;
import forge.deck.Deck;
import forge.game.*;
import forge.game.card.*;
import forge.game.player.*;
import forge.game.zone.ZoneType;
import forge.util.Lang;
import forge.util.Localizer;
import java.io.PrintWriter;
import java.util.ArrayList;
import java.util.List;

public class Reference {
    static String profile = "Default";

    static RegisteredPlayer registered(String name) {
        LobbyPlayerAi lobby = new LobbyPlayerAi(name, null);
        lobby.setAiProfile(profile);
        return new RegisteredPlayer(new Deck(name)).setPlayer(lobby);
    }

    static Card fixture(Player p, boolean land, int power, int toughness, String keyword) {
        Game game = p.getGame();
        Card card = new Card(game.nextCardId(), game) {
            @Override public CardRules getRules() { return null; }
            @Override public forge.item.IPaperCard getPaperCard() { return null; }
            @Override public String getAbilityText(CardState state) { return ""; }
            @Override public int getCMC() { return getManaCost().getCMC(); }
        };
        card.setName(land ? "Forest" : "Probe");
        card.setOwner(p);
        card.setController(p, 0);
        card.setType(CardType.parse(land ? "Basic Land Forest" : "Creature", false));
        card.setManaCost(ManaCost.get(land ? 0 : 3));
        if (!land) {
            card.setBasePower(power);
            card.setBaseToughness(toughness);
            if (!keyword.isEmpty()) card.addIntrinsicKeyword(keyword);
        }
        return card;
    }

    public static void main(String[] args) throws Exception {
        if (args.length > 2) profile = args[2];
        Localizer.getInstance().initialize("en-US", args[0] + "/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.BASIC_TYPES.add("Forest");
        AiProfileUtil.loadAllProfiles(args[0] + "/ai/");
        var players = List.of(registered("A"), registered("B"));
        var rules = new GameRules(GameType.Constructed);
        var game = new Game(players, rules, new Match(rules, players, "Test"));
        var p = game.getPlayers().get(0);
        var q = game.getPlayers().get(1);
        var eval = new CreatureEvaluator();
        try (var out = new PrintWriter(args[1])) {
            for (var kw : List.of("", "Flying", "Vigilance", "Trample", "Lifelink", "Double strike",
                    "First strike", "Deathtouch", "Defender", "Indestructible", "Menace", "Reach",
                    "Hexproof", "Infect", "Shroud", "Fear", "Wither", "Intimidate")) {
                out.println(kw + "=" + eval.evaluateCreature(fixture(p, false, 3, 2, kw)));
            }
            var pool = new ArrayList<Card>();
            for (int i = 0; i < 64; i++) pool.add(fixture(p, i < 32, 3, 2, ""));
            for (int n : List.of(0, 4, 13, 20)) {
                p.getZone(ZoneType.Library).setCards(pool.subList(32-n, 64-n));
                for (int r = 0; r < 5; r++) {
                    out.print("mulligan " + n + " " + r + " ");
                    for (int l = 0; l <= 7; l++) {
                        var hand = new CardCollection(pool.subList(32-l, 39-l));
                        out.print(ComputerUtil.scoreHand(hand, p, r) <= 0 ? "1" : "0");
                    }
                    out.println();
                }
            }
            var keywords = List.of("", "First strike", "Double strike", "Indestructible", "Deathtouch");
            for (int a = 0; a < keywords.size(); a++) {
                for (int b = 0; b < keywords.size(); b++) {
                    for (int size = 1; size <= 5; size++) {
                        Card attacker = fixture(p, false, 3, 2, keywords.get(a));
                        Card blocker = fixture(q, false, size, size, keywords.get(b));
                        boolean lose = ComputerUtilCombat.canDestroyAttacker(q, attacker, blocker, null, true);
                        boolean kill = ComputerUtilCombat.canDestroyBlocker(p, blocker, attacker, null, true);
                        out.printf("combat %d %d %d %b %b%n", a, b, size, lose, kill);
                    }
                }
            }
            var board = new ArrayList<Card>();
            for (int i = 0; i < 8; i++) board.add(fixture(p, true, 0, 0, ""));
            var top = fixture(p, true, 0, 0, "");
            if (!top.isBasicLand() || !top.hasABasicLandType()) throw new AssertionError("Basic land fixture");
            for (int n = 0; n <= board.size(); n++) {
                p.getZone(ZoneType.Battlefield).setCards(board.subList(0, n));
                out.print("scry " + n + " ");
                for (int held = 0; held <= 7; held++) {
                    p.getZone(ZoneType.Hand).setCards(pool.subList(32-held, 39-held));
                    out.print(ComputerUtil.scryWillMoveCardToBottomOfLibrary(p, top) ? "1" : "0");
                }
                out.println();
            }
            p.getZone(ZoneType.Battlefield).setCards(List.of());
            for (int r = 1; r <= 4; r++) {
                out.print("bottom " + r + " ");
                for (int held = 0; held <= 7; held++) {
                    p.getZone(ZoneType.Hand).setCards(pool.subList(32-held, 39-held));
                    int count = 0;
                    for (Card card : p.getController().tuckCardsViaMulligan(p, r)) {
                        if (card.isLand()) count++;
                    }
                    out.print(count);
                }
                out.println();
            }

            forge.util.MyRandom.setRandom(new java.util.Random(7));
            p.getZone(ZoneType.Hand).setCards(List.of());
            game.getPhaseHandler().devModeSet(forge.game.phase.PhaseType.COMBAT_DECLARE_ATTACKERS, p, false, 5);
            for (var kw : List.of("", "Flying", "Deathtouch", "First strike", "Double strike", "Menace", "Trample", "Indestructible")) {
                out.print("attack " + (kw.isEmpty() ? "Vanilla" : kw.replace(" ", "_")) + " ");
                for (int n = 0; n <= 6; n++) {
                    forge.util.MyRandom.setRandom(new java.util.Random(7));
                    var a = fixture(p, false, 3, 2, kw);
                    a.setSickness(false);
                    p.getZone(ZoneType.Battlefield).setCards(List.of(a));
                    var b = fixture(q, false, n, n, "");
                    q.getZone(ZoneType.Battlefield).setCards(n == 0 ? List.of() : List.of(b));
                    var combat = new forge.game.combat.Combat(p);
                    game.getPhaseHandler().setCombat(combat);
                    p.getController().declareAttackers(p, combat);
                    out.print(combat.isAttacking(a) ? "1" : "0");
                }
                out.println();
            }
            game.getPhaseHandler().devModeSet(forge.game.phase.PhaseType.COMBAT_DECLARE_BLOCKERS, p, false, 5);
            for (var kw : List.of("", "First strike", "Double strike", "Indestructible", "Deathtouch")) {
                out.print("block " + (kw.isEmpty() ? "Vanilla" : kw.replace(" ", "_")) + " ");
                for (int n = 1; n <= 6; n++) {
                    forge.util.MyRandom.setRandom(new java.util.Random(7));
                    var a = fixture(p, false, 3, 2, "");
                    a.setSickness(false);
                    p.getZone(ZoneType.Battlefield).setCards(List.of(a));
                    var b = fixture(q, false, n, n, kw);
                    q.getZone(ZoneType.Battlefield).setCards(List.of(b));
                    var combat = new forge.game.combat.Combat(p);
                    game.getPhaseHandler().setCombat(combat);
                    combat.addAttacker(a, q);
                    q.getController().declareBlockers(q, combat);
                    out.print(!combat.getBlockers(a).isEmpty() ? "1" : "0");
                }
                out.println();
            }
        }
    }
}
