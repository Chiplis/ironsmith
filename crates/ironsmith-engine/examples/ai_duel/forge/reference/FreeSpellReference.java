// SPDX-License-Identifier: GPL-3.0-or-later
// ComputerUtilAbility.saEvaluator's FreeSpellAI step and the
// PlayBeforeLandDrop pass of AiController.chooseSpellAbilityToPlay: the
// first play of a first main phase. The hint cards are the real Forge
// scripts, renamed; the other cards are plain fillers.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.nio.file.*;
import java.util.*;

public class FreeSpellReference extends Reference {
    static String res;

    static List<String> forge(String file, String name) {
        try {
            var lines = new ArrayList<String>();
            for (String line : Files.readAllLines(Path.of(res, "cardsfolder", file))) {
                lines.add(line.startsWith("Name:") ? "Name:" + name : line);
            }
            return lines;
        } catch (java.io.IOException e) {
            throw new RuntimeException(e);
        }
    }

    static List<String> script(char kind) {
        return switch (kind) {
            case 'F' -> forge("f/frantic_search.txt", "Frantic");
            case 'S' -> forge("s/snap.txt", "Snap");
            case 'C' -> forge("c/cloud_of_faeries.txt", "Cloud");
            case 'B' -> forge("b/burning_tree_emissary.txt", "Emissary");
            case 'U' -> forge("p/priest_of_urabrask.txt", "Priest");
            case 'H' -> forge("h/hidden_herbalists.txt", "Herbalists");
            case 'T' -> forge("t/treachery.txt", "Treachery");
            case 'M' -> forge("m/mox_diamond.txt", "Mox");
            case 'W' -> forge("t/thundering_wurm.txt", "Wurm");
            case 'E' -> forge("s/scorched_earth.txt", "Scorch");
            case 'd' -> List.of("Name:Divination", "ManaCost:1 U", "Types:Sorcery",
                "A:SP$ Draw | NumCards$ 2 | SpellDescription$ Draw two cards.", "Oracle:Draw two cards.");
            case 't' -> List.of("Name:Bear3", "ManaCost:3", "Types:Creature Beast", "PT:3/3", "Oracle:");
            case 'o' -> List.of("Name:Elf", "ManaCost:1", "Types:Creature Elf", "PT:1/1", "Oracle:");
            case 'z' -> List.of("Name:Trinket", "ManaCost:0", "Types:Artifact", "Oracle:");
            default -> throw new IllegalArgumentException("kind " + kind);
        };
    }

    static Card card(Player p, char kind) {
        if (kind == 'L') return LandReference.land(p, 4);
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(script(kind)), "TST", CardRarity.Common), p);
    }

    // Our lands cycle Island, Mountain, Forest, Island, Swamp.
    static final int[] OURS = {1, 3, 4, 1, 2};

    static void row(PrintWriter out, String scenario, int phase, String hand, int lands) {
        var entries = List.of(registered("A"), registered("B"));
        var rules = new GameRules(GameType.Constructed);
        var game = new Game(entries, rules, new Match(rules, entries, "FreeSpell"));
        game.setAge(GameStage.Play);
        var p = game.getPlayers().get(0);
        var q = game.getPlayers().get(1);
        game.getPhaseHandler().devModeSet(phase == 1 ? PhaseType.MAIN1 : PhaseType.MAIN2, p, false, 5);
        p.getZone(ZoneType.Library).setCards(StrategyReference.creatures(p, 20));
        q.getZone(ZoneType.Library).setCards(StrategyReference.creatures(q, 20));
        var mine = new ArrayList<Card>();
        for (int i = 0; i < lands; i++) mine.add(LandReference.land(p, OURS[i % OURS.length]));
        p.getZone(ZoneType.Battlefield).setCards(mine);
        var theirs = new ArrayList<Card>();
        for (int i = 0; i < 3; i++) theirs.add(LandReference.land(q, 0));
        theirs.add(CurveReference.card(q, 2));
        q.getZone(ZoneType.Battlefield).setCards(theirs);
        for (Card c : mine) c.setSickness(false);
        for (Card c : theirs) c.setSickness(false);
        var held = new ArrayList<Card>();
        for (char c : hand.toCharArray()) held.add(card(p, c));
        p.getZone(ZoneType.Hand).setCards(held);
        MyRandom.setRandom(new Random(0));
        var plays = ((PlayerControllerAi) p.getController()).getAi().chooseSpellAbilityToPlay();
        String chosen = plays == null || plays.isEmpty() ? "pass" : plays.getFirst().getHostCard().getName();
        out.printf("%s %s %d %s %d %s%n", profile, scenario, phase, hand, lands, chosen);
    }

    public static void main(String[] args) throws Exception {
        res = args[0];
        Localizer.getInstance().initialize("en-US", args[0] + "/languages/");
        Lang.createInstance("en-US");
        for (String type : LandReference.names) CardType.Constant.BASIC_TYPES.add(type);
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        AiProfileUtil.loadAllProfiles(args[0] + "/ai/");
        var empty = Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path = empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path, null, false), null, path, path, path, "LATEST_ART_ALL_EDITIONS", false, true);
        try (var out = new PrintWriter(args[1])) {
            for (String mode : List.of("Default", "Reckless", "Cautious", "Experimental")) {
                profile = mode;
                // A: FreeSpellAI sorts first after zero-cost spells. The
                // first main phase holds most creatures and draw spells.
                for (String hand : List.of("dt", "Fdt", "dtF", "Cdt", "tdC", "Bdt", "Udt", "Hdt", "Sdt", "Tdt", "Czt", "Ct")) {
                    for (int lands = 2; lands <= 5; lands++) row(out, "A", 2, hand, lands);
                }
                // B: PlayBeforeLandDrop is offered before the land.
                for (String hand : List.of("Lo", "LMo", "LoM", "LWo", "LLWo", "W", "LMd", "M", "LLEo", "LE")) {
                    for (int phase = 1; phase <= 2; phase++) {
                        for (int lands = 1; lands <= 3; lands++) row(out, "B", phase, hand, lands);
                    }
                }
            }
        }
    }
}
