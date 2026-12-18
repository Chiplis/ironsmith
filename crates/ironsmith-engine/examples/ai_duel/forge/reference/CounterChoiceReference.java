// SPDX-License-Identifier: GPL-3.0-or-later
// AiController.chooseCounterSpell and getPossibleETBCounters: which of
// several playable counters the AI picks for an opposing 4-MV spell.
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
import java.util.*;

public class CounterChoiceReference extends Reference {
    // Hand counters: a Hard, b Leak, c Daze, d Negate, g Disallow, s Snake,
    // h Stifle, t Binder (ETB counter of an activated or triggered ability).
    // Battlefield counters: e Warden (activated), f Brooch (discard hand).
    static List<String> script(char kind) {
        return switch (kind) {
            case 'a' -> List.of("Name:Hard", "ManaCost:U U", "Types:Instant",
                "A:SP$ Counter | TargetType$ Spell | ValidTgts$ Card | SpellDescription$ Counter target spell.",
                "Oracle:Counter target spell.");
            case 'b' -> List.of("Name:Leak", "ManaCost:1 U", "Types:Instant",
                "A:SP$ Counter | TargetType$ Spell | ValidTgts$ Card | UnlessCost$ 3 | SpellDescription$ Counter target spell unless its controller pays {3}.",
                "Oracle:Counter target spell unless its controller pays {3}.");
            case 'c' -> List.of("Name:Daze", "ManaCost:1 U", "Types:Instant",
                "S:Mode$ AlternativeCost | ValidSA$ Spell.Self | EffectZone$ All | Cost$ Return<1/Island> | Description$ You may return an Island you control to its owner's hand rather than pay this spell's mana cost.",
                "A:SP$ Counter | TargetType$ Spell | ValidTgts$ Card | UnlessCost$ 1 | SpellDescription$ Counter target spell unless its controller pays {1}.",
                "Oracle:Counter target spell unless its controller pays {1}.");
            case 'd' -> List.of("Name:Negate", "ManaCost:1 U", "Types:Instant",
                "A:SP$ Counter | TargetType$ Spell | ValidTgts$ Card.nonCreature | SpellDescription$ Counter target noncreature spell.",
                "Oracle:Counter target noncreature spell.");
            case 'g' -> List.of("Name:Disallow", "ManaCost:1 U U", "Types:Instant",
                "A:SP$ Counter | TargetType$ Spell,Activated,Triggered | ValidTgts$ Card | SpellDescription$ Counter target spell, activated ability, or triggered ability.",
                "Oracle:Counter target spell, activated ability, or triggered ability.");
            case 'e' -> List.of("Name:Warden", "ManaCost:1 U", "Types:Creature Wizard", "PT:1/1",
                "A:AB$ Counter | Cost$ U T | TargetType$ Spell | ValidTgts$ Card | SpellDescription$ Counter target spell.",
                "Oracle:{U}, {T}: Counter target spell.");
            case 'f' -> List.of("Name:Brooch", "ManaCost:4", "Types:Artifact",
                "A:AB$ Counter | Cost$ 2 T Discard<0/Hand> | TargetType$ Spell | ValidTgts$ Card.nonCreature | AILogic$ NullBrooch | SpellDescription$ Counter target noncreature spell.",
                "Oracle:{2}, {T}, Discard your hand: Counter target noncreature spell.");
            case 's' -> List.of("Name:Snake", "ManaCost:3 U", "Types:Creature Snake", "PT:2/2", "K:Flash",
                "T:Mode$ ChangesZone | ValidCard$ Card.Self | Origin$ Any | Destination$ Battlefield | Execute$ TrigCounter | TriggerDescription$ When CARDNAME enters, counter target spell.",
                "SVar:TrigCounter:DB$ Counter | TargetType$ Spell | ValidTgts$ Card",
                "Oracle:Flash\\nWhen CARDNAME enters, counter target spell.");
            case 'h' -> List.of("Name:Stifle", "ManaCost:U", "Types:Instant",
                "A:SP$ Counter | ValidTgts$ Card,Emblem | TargetType$ Activated,Triggered | SpellDescription$ Counter target activated or triggered ability.",
                "Oracle:Counter target activated or triggered ability.");
            case 't' -> List.of("Name:Binder", "ManaCost:2 U", "Types:Creature Merfolk Wizard", "PT:3/2", "K:Flash",
                "T:Mode$ ChangesZone | ValidCard$ Card.Self | Origin$ Any | Destination$ Battlefield | Execute$ TrigCounterAbility | TriggerDescription$ When CARDNAME enters, counter target activated or triggered ability.",
                "SVar:TrigCounterAbility:DB$ Counter | TargetType$ Activated,Triggered | ValidTgts$ Card,Emblem",
                "Oracle:Flash\\nWhen CARDNAME enters, counter target activated or triggered ability.");
            default -> throw new IllegalArgumentException("kind " + kind);
        };
    }
    static Card card(Player p, char kind) {
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(script(kind)), "TST", CardRarity.Common), p);
    }
    // The opposing stack object: a 4/4 creature spell, a noncreature draw
    // spell, or (kind 2) the {4}, {T} draw ability of a Seer.
    static Card spell(Player p, int kind) {
        if (kind == 2) {
            var seer = CardRules.fromScript(List.of("Name:Seer", "ManaCost:2 U", "Types:Creature Human Wizard", "PT:1/1",
                "A:AB$ Draw | Cost$ 4 T | NumCards$ 1 | SpellDescription$ Draw a card.", "Oracle:{4}, {T}: Draw a card."));
            return Card.fromPaperCard(new PaperCard(seer, "TST", CardRarity.Common), p);
        }
        var rules = kind == 0
            ? CardRules.fromScript(List.of("Name:Spell", "ManaCost:4", "Types:Creature Beast", "PT:4/4", "Oracle:"))
            : CardRules.fromScript(List.of("Name:Spell", "ManaCost:4", "Types:Sorcery",
                "A:SP$ Draw | NumCards$ 2 | SpellDescription$ Draw two cards.", "Oracle:Draw two cards."));
        return Card.fromPaperCard(new PaperCard(rules, "TST", CardRarity.Common), p);
    }
    // hand letters, battlefield letters, graveyard letters, filler cards in hand.
    static void row(PrintWriter out, String hand, String field, String yard, int filler, int lands, int kind) {
        var entries = List.of(registered("A"), registered("B"));
        var rules = new GameRules(GameType.Constructed);
        var game = new Game(entries, rules, new Match(rules, entries, "CounterChoice"));
        game.setAge(GameStage.Play);
        var p = game.getPlayers().get(0);
        var q = game.getPlayers().get(1);
        game.getPhaseHandler().devModeSet(PhaseType.MAIN2, q, false, 8);
        p.getZone(ZoneType.Library).setCards(StrategyReference.creatures(p, 20));
        q.getZone(ZoneType.Library).setCards(StrategyReference.creatures(q, 20));
        var mine = new ArrayList<Card>();
        for (int i = 0; i < 4; i++) mine.add(LandReference.land(p, 1));
        for (char c : field.toCharArray()) {
            var permanent = card(p, c);
            permanent.setSickness(false);
            mine.add(permanent);
        }
        p.getZone(ZoneType.Battlefield).setCards(mine);
        for (Card c : mine) c.setSickness(false);
        var theirs = new ArrayList<Card>();
        for (int i = 0; i < lands; i++) theirs.add(LandReference.land(q, 1));
        var source = spell(q, kind);
        if (kind == 2) theirs.add(source);
        q.getZone(ZoneType.Battlefield).setCards(theirs);
        for (Card c : theirs) c.setSickness(false);
        var held = new ArrayList<Card>();
        for (char c : hand.toCharArray()) held.add(card(p, c));
        for (int i = 0; i < filler; i++) held.add(LandReference.land(p, 0));
        p.getZone(ZoneType.Hand).setCards(held);
        var grave = new ArrayList<Card>();
        for (char c : yard.toCharArray()) grave.add(card(p, c));
        p.getZone(ZoneType.Graveyard).setCards(grave);
        var top = kind == 2
            ? source.getSpellAbilities().stream().filter(sa -> sa.isActivatedAbility()).findFirst().get()
            : source.getFirstSpellAbility();
        top.setActivatingPlayer(q);
        game.getStack().add(top);
        if (game.getStack().isEmpty()) throw new AssertionError();
        MyRandom.setRandom(new Random(7));
        var plays = ((PlayerControllerAi) p.getController()).getAi().chooseSpellAbilityToPlay();
        String chosen = plays == null ? "pass" : plays.getFirst().getHostCard().getName();
        if (plays != null && plays.getFirst().getPayCosts().hasSpecificCostType(forge.game.cost.CostReturn.class)) {
            chosen += "+alt";
        }
        out.printf("%s %s %s %s %d %d %d %s%n", profile, hand.isEmpty() ? "-" : hand,
            field.isEmpty() ? "-" : field, yard.isEmpty() ? "-" : yard, filler, lands, kind, chosen);
    }
    public static void main(String[] args) throws Exception {
        Localizer.getInstance().initialize("en-US", args[0] + "/languages/");
        Lang.createInstance("en-US");
        for (String type : LandReference.names) CardType.Constant.BASIC_TYPES.add(type);
        AiProfileUtil.loadAllProfiles(args[0] + "/ai/");
        var empty = java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path = empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path, null, false), null, path, path, path, "LATEST_ART_ALL_EDITIONS", false, true);
        // hand, battlefield, filler
        String[][] sets = {
            {"ab", "", "0"}, {"ba", "", "0"}, {"ac", "", "0"}, {"ca", "", "0"}, {"bc", "", "0"},
            {"ad", "", "0"}, {"dg", "", "0"}, {"ga", "", "0"}, {"bd", "", "0"},
            {"ab", "e", "0"}, {"c", "e", "0"}, {"", "ef", "0"}, {"d", "f", "0"},
            {"", "f", "2"}, {"", "ef", "5"}, {"abg", "", "0"},
        };
        try (var out = new PrintWriter(args[1])) {
            for (String mode : List.of("Default", "Cautious", "Experimental", "Reckless")) {
                profile = mode;
                for (int kind = 0; kind < 2; kind++) {
                    for (var set : sets) {
                        for (int lands = 0; lands <= 4; lands++) {
                            row(out, set[0], set[1], "", Integer.parseInt(set[2]), lands, kind);
                        }
                    }
                    // getPossibleETBCounters: only when no direct counter is WillPlay.
                    // The opposing ability rows follow the spell rows.
                    for (String direct : List.of("", "a", "b", "d")) {
                        for (int lands : new int[] {0, 3}) {
                            row(out, "s" + direct, "", "", 0, lands, kind);
                            if (!direct.isEmpty()) row(out, direct + "s", "", "", 0, lands, kind);
                            row(out, direct, "", "s", 0, lands, kind);
                        }
                    }
                }
                // An opposing activated ability: Binder's entry trigger counters
                // abilities (Tishana's Tidebinder, Green Slime).
                for (String[] set : new String[][] {{"t", ""}, {"th", ""}, {"ht", ""}, {"tg", ""}, {"ta", ""}, {"h", "t"}, {"", "t"}}) {
                    for (int lands : new int[] {0, 3}) row(out, set[0], "", set[1], 0, lands, 2);
                }
            }
        }
    }
}
