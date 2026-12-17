// SPDX-License-Identifier: GPL-3.0-or-later
// ChooseCardAi validity gates and chooseSingleCard logics, plus
// ReplaceDamageAi.chooseSingleCard, on synthetic boards. The choice rows
// resolve Forge's real ChooseCardEffect so the AI sees the same pools,
// amounts and chooser order as in a game.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.ability.AbilityFactory;
import forge.game.ability.effects.ChooseCardEffect;
import forge.game.card.Card;
import forge.game.card.CardCollection;
import forge.game.card.CardLists;
import forge.game.card.CounterEnumType;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.spellability.SpellAbility;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class ChooseCardReference extends ControlReference {
    // Digits and the ControlReference letters, plus:
    // X artifact creature 3/3 (4), J indestructible artifact (2),
    // K artifact with a tap ability (2), Y 2/2 infect (2), Z 2/2 lifelink (2).
    // '*' taps the previous card.
    static List<Card> build(Player owner, String group) {
        var cards = new ArrayList<Card>();
        for (char k : group.toCharArray()) {
            if (k == '-') continue;
            if (k == '*') {
                cards.get(cards.size() - 1).setTapped(true);
                continue;
            }
            if (Character.isDigit(k) && k != '0') {
                cards.add(CurveReference.card(owner, k - '0'));
                continue;
            }
            if (k == 'D' || k == 'I') {
                cards.add(FightReference.army(owner, String.valueOf(k)).get(0));
                continue;
            }
            var lines = new ArrayList<>(List.of("Name:Probe" + k, "Oracle:Test."));
            switch (k) {
                case 'B' -> lines.addAll(List.of("ManaCost:1", "Types:Artifact"));
                case 'H' -> lines.addAll(List.of("ManaCost:11", "Types:Artifact"));
                case 'A' -> lines.addAll(List.of("ManaCost:7", "Types:Artifact"));
                case 'E' -> lines.addAll(List.of("ManaCost:8", "Types:Enchantment"));
                case '0' -> lines.addAll(List.of("ManaCost:5", "Types:Creature", "PT:0/6"));
                case 'F' -> lines.addAll(List.of("ManaCost:3", "Types:Creature", "PT:5/5", "K:Defender"));
                case 'L' -> lines.addAll(List.of("ManaCost:no cost", "Types:Basic Land Forest"));
                case 'X' -> lines.addAll(List.of("ManaCost:4", "Types:Artifact Creature", "PT:3/3"));
                case 'J' -> lines.addAll(List.of("ManaCost:2", "Types:Artifact", "K:Indestructible"));
                case 'K' -> lines.addAll(List.of("ManaCost:2", "Types:Artifact",
                        "A:AB$ Draw | Cost$ T | NumCards$ 1 | SpellDescription$ Draw a card."));
                case 'Y' -> lines.addAll(List.of("ManaCost:2", "Types:Creature", "PT:2/2", "K:Infect"));
                case 'Z' -> lines.addAll(List.of("ManaCost:2", "Types:Creature", "PT:2/2", "K:Lifelink"));
                default -> throw new AssertionError(k);
            }
            cards.add(Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines), "TST", CardRarity.Common), owner));
        }
        return cards;
    }

    static List<Card> place(Player owner, String group) {
        var cards = build(owner, group);
        for (var c : cards) c.setSickness(false);
        owner.getZone(ZoneType.Battlefield).setCards(cards);
        return cards;
    }

    static Card host(Player p, String name, String types, String... lines) {
        var all = new ArrayList<>(List.of("Name:" + name, "ManaCost:2", "Types:" + types, "Oracle:Test."));
        all.addAll(List.of(lines));
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(all), "TST", CardRarity.Common), p);
    }

    static String indexes(List<Card> all, Iterable<Card> chosen) {
        var sb = new StringBuilder();
        for (var c : chosen) sb.append((char) ('a' + all.indexOf(c)));
        return sb.length() == 0 ? "-" : sb.toString();
    }

    static String resolve(SpellAbility sa, List<Card> all) {
        sa.getHostCard().setChosenCards(new CardCollection());
        new ChooseCardEffect().resolve(sa);
        return indexes(all, sa.getHostCard().getChosenCards());
    }

    // Chosen cards would otherwise persist on the host from an earlier row.
    static boolean gate(Player p, SpellAbility sa) {
        sa.getHostCard().setChosenCards(new CardCollection());
        sa.resetTargets();
        return SpellApiToAi.Converter.get(sa).canPlayWithSubs(p, sa).willingToPlay();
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
        var mineBoards = List.of("-", "1", "2", "5", "I", "0", "12", "35", "IL", "D4", "0F", "2*5");
        var theirBoards = List.of("-", "1", "3", "5", "14", "23", "45", "I4", "55", "1*4", "4*5", "3D2");
        try (var out = new PrintWriter(args[1])) {
            for (String mode : List.of("Default", "Cautious", "Reckless", "Experimental")) {
                profile = mode;
                var entries = List.of(registered("A"), registered("B"));
                var rules = new GameRules(GameType.Constructed);
                var game = new Game(entries, rules, new Match(rules, entries, "ChooseCard"));
                game.setAge(GameStage.Play);
                var p = game.getPlayers().get(0);
                var q = game.getPlayers().get(1);
                var ph = game.getPhaseHandler();
                var duneblast = host(p, "Duneblast", "Sorcery",
                        "A:SP$ ChooseCard | Defined$ You | Amount$ 1 | Choices$ Creature | ChoiceTitle$ Choose a creature | AILogic$ Duneblast | SubAbility$ DBDestroyAll | SpellDescription$ Choose up to one creature. Destroy the rest.",
                        "SVar:DBDestroyAll:DB$ DestroyAll | ValidCards$ Creature.nonChosenCard");
                var warCry = host(p, "Goblin War Cry", "Sorcery",
                        "A:SP$ ChooseCard | ValidTgts$ Opponent | Mandatory$ True | Choices$ Creature.TargetedPlayerCtrl | SubAbility$ DBPumpAll | AILogic$ BestBlocker | SpellDescription$ Choose.",
                        "SVar:DBPumpAll:DB$ PumpAll | ValidCards$ Creature.nonChosenCard+TargetedPlayerCtrl | KW$ HIDDEN CARDNAME can't block.");
                var slaughter = host(p, "Slaughter the Strong", "Sorcery",
                        "A:SP$ ChooseCard | Defined$ Player | WithTotalPower$ 4 | Reveal$ True | SubAbility$ SacAllOthers | AILogic$ NegativePowerFirst | SpellDescription$ Choose.",
                        "SVar:SacAllOthers:DB$ SacrificeAll | ValidCards$ Creature.!ChosenCard");
                var shell = host(p, "Sadistic Shell Game", "Sorcery",
                        "A:SP$ ChooseCard | Choices$ Creature.YouDontCtrl | Reveal$ True | Defined$ Player | StartingWith$ Opponent | Mandatory$ True | ChoiceTitle$ Choose a creature to destroy | AILogic$ OppPreferred | SubAbility$ DBDestroy | SpellDescription$ Choose.",
                        "SVar:DBDestroy:DB$ DestroyAll | ValidCards$ Card.ChosenCard | StackDescription$ None");
                for (var c : List.of(duneblast, warCry, slaughter, shell)) {
                    c.getFirstSpellAbility().setActivatingPlayer(p);
                }
                for (String mine : mineBoards)
                for (String theirs : theirBoards)
                for (int life : new int[]{3, 20}) {
                    ph.devModeSet(PhaseType.MAIN1, p, false, 6);
                    var all = new ArrayList<Card>(place(p, mine));
                    all.addAll(place(q, theirs));
                    p.setLife(life, null);
                    q.setLife(20, null);
                    p.getZone(ZoneType.Hand).setCards(List.of(duneblast, warCry, slaughter, shell));
                    var sa = duneblast.getFirstSpellAbility();
                    out.printf("D %s %s %s %d %d %s%n", mode, mine, theirs, life, gate(p, sa) ? 1 : 0, resolve(sa, all));
                    sa = warCry.getFirstSpellAbility();
                    boolean cry = gate(p, sa);
                    sa.resetTargets();
                    sa.getTargets().add(q);
                    out.printf("W %s %s %s %d %d %s%n", mode, mine, theirs, life, cry ? 1 : 0, resolve(sa, all));
                    sa = slaughter.getFirstSpellAbility();
                    out.printf("S %s %s %s %d %d %s%n", mode, mine, theirs, life, gate(p, sa) ? 1 : 0, resolve(sa, all));
                    sa = shell.getFirstSpellAbility();
                    out.printf("G %s %s %s %d %d %s%n", mode, mine, theirs, life, gate(p, sa) ? 1 : 0, resolve(sa, all));
                }
                if (!mode.equals("Default")) continue;
                // Mount Doom's choice (Amount$ 2, AILogic$ Duneblast) on a
                // sorcery host: Forge repeats the best creature and its
                // CardCollection keeps one copy.
                var doom = host(p, "Mount Doom", "Sorcery",
                        "A:SP$ ChooseCard | Defined$ You | Amount$ 2 | Choices$ Creature | ChoiceTitle$ Choose up to two creatures | AILogic$ Duneblast | SubAbility$ DBDestroyAll | SpellDescription$ Choose up to two creatures, then destroy the rest.",
                        "SVar:DBDestroyAll:DB$ DestroyAll | ValidCards$ Creature.nonChosenCard | StackDescription$ None");
                var doom_sa = doom.getFirstSpellAbility();
                doom_sa.setActivatingPlayer(p);
                for (String mine : mineBoards)
                for (String theirs : theirBoards) {
                    ph.devModeSet(PhaseType.MAIN1, p, false, 6);
                    var all = new ArrayList<Card>(place(p, mine));
                    all.addAll(place(q, theirs));
                    out.printf("U %s %s %s%n", mine, theirs, resolve(doom_sa, all));
                }
                // Orzhov Advokist: both players choose; ai is the activator or not.
                var advokist = host(p, "Orzhov Advokist", "Creature", "PT:1/4");
                var adv = AbilityFactory.getAbility("DB$ ChooseCard | Defined$ Player | Amount$ 1 | MinAmount$ 0 | Choices$ Creature | ControlledByPlayer$ Chooser | AILogic$ OrzhovAdvokist", advokist);
                for (String mine : mineBoards)
                for (String theirs : theirBoards) {
                    ph.devModeSet(PhaseType.UPKEEP, p, false, 6);
                    var all = new ArrayList<Card>(place(p, mine));
                    all.add(advokist);
                    p.getZone(ZoneType.Battlefield).add(advokist);
                    all.addAll(place(q, theirs));
                    adv.setActivatingPlayer(p);
                    out.printf("O %s %s %s%n", mine, theirs, resolve(adv, all));
                }
                // Tangle Wire: the active player taps N of their untapped
                // artifacts, creatures and lands.
                var wire = host(p, "Tangle Wire", "Artifact");
                var tap = AbilityFactory.getAbility("DB$ ChooseCard | Defined$ Player.Active | Choices$ Artifact.untapped+ActivePlayerCtrl,Creature.untapped+ActivePlayerCtrl,Land.untapped+ActivePlayerCtrl | Amount$ X | Mandatory$ True | AILogic$ TangleWire", wire);
                tap.setSVar("X", "Count$CardCounters.FADE");
                for (String board : List.of("-", "L", "LL", "1L", "B1L", "K1L", "KB", "L*BK", "2*4L", "5H", "EL3", "J1K", "123", "XLL", "L1*5*"))
                for (int active = 0; active < 2; active++)
                for (int fade = 1; fade <= 3; fade++) {
                    var who = active == 0 ? p : q;
                    ph.devModeSet(PhaseType.UPKEEP, who, false, 6);
                    var all = new ArrayList<Card>(place(p, active == 0 ? board : "1"));
                    wire.setTapped(false);
                    p.getZone(ZoneType.Battlefield).add(wire);
                    all.add(wire);
                    all.addAll(place(q, active == 1 ? board : "1"));
                    wire.setCounters(CounterEnumType.FADE, fade);
                    tap.setActivatingPlayer(p);
                    out.printf("T %s %d %d %s%n", board, active, fade, resolve(tap, all));
                }
                // Phylactery Lich: put the counter on an artifact you control.
                var lich = host(p, "Phylactery Lich", "Creature", "PT:5/5", "K:Indestructible");
                var phyl = AbilityFactory.getAbility("DB$ ChooseCard | Choices$ Artifact.YouCtrl | Mandatory$ True | AILogic$ Phylactery", lich);
                for (String board : List.of("B", "BH", "HB", "J", "JB", "BJ", "X", "XB", "AX", "XJ", "XX", "AH", "JJ", "1X", "BAH", "XJB"))
                for (String theirs : List.of("-", "B", "J")) {
                    ph.devModeSet(PhaseType.MAIN1, p, false, 6);
                    var all = new ArrayList<Card>(place(p, board));
                    all.addAll(place(q, theirs));
                    phyl.setActivatingPlayer(p);
                    out.printf("P %s %s %s%n", board, theirs, resolve(phyl, all));
                }
                // Stronghold Gambit: each player chooses a card in hand.
                var gambit = host(p, "Stronghold Gambit", "Sorcery");
                var hand = AbilityFactory.getAbility("DB$ ChooseCard | Defined$ You | Choices$ Card.YouOwn | ChoiceZone$ Hand | AILogic$ LowestCMCCreature | Mandatory$ True", gambit);
                for (String cards : List.of("1", "L", "B", "LB", "5L", "53", "35", "0", "02", "BH", "L41", "E2", "FB", "I1"))
                for (int seat = 0; seat < 2; seat++) {
                    var who = seat == 0 ? p : q;
                    ph.devModeSet(PhaseType.MAIN1, p, false, 6);
                    place(p, "-");
                    place(q, "-");
                    var held = build(who, cards);
                    who.getZone(ZoneType.Hand).setCards(held);
                    gambit.setOwner(who);
                    gambit.setController(who, 0);
                    hand.setActivatingPlayer(who);
                    out.printf("L %s %d %s%n", cards, seat, resolve(hand, held));
                    who.getZone(ZoneType.Hand).setCards(List.of());
                }
                gambit.setOwner(p);
                gambit.setController(p, 0);
                // Monomania: AtLeast2 gate; the opponent keeps getBestAI.
                var mono = host(p, "Monomania", "Sorcery",
                        "A:SP$ ChooseCard | ValidTgts$ Player | Mandatory$ True | Choices$ Card | SubAbility$ DBDiscard | AILogic$ AtLeast2 | TargetControls$ True | ChoiceZone$ Hand | SpellDescription$ Choose.",
                        "SVar:DBDiscard:DB$ Discard | Defined$ Targeted | Mode$ Defined | DefinedCards$ ValidHand Card.!ChosenCard+OwnedBy Targeted");
                var mono_sa = mono.getFirstSpellAbility();
                mono_sa.setActivatingPlayer(p);
                for (String cards : List.of("-", "1", "L", "12", "LB", "5L", "53", "B2H", "E1L", "LLL", "0F"))
                for (String mine : List.of("-", "1")) {
                    ph.devModeSet(PhaseType.MAIN1, p, false, 6);
                    place(p, mine);
                    place(q, "-");
                    var held = build(q, cards);
                    q.getZone(ZoneType.Hand).setCards(held);
                    p.getZone(ZoneType.Hand).setCards(List.of(mono));
                    boolean play = gate(p, mono_sa);
                    mono_sa.resetTargets();
                    mono_sa.getTargets().add(q);
                    out.printf("M %s %s %d %s%n", cards, mine, play ? 1 : 0, resolve(mono_sa, held));
                }
                // ReplaceDamageAi: the source a prevention shield applies to.
                var shield = host(p, "Shield", "Artifact");
                var replace = AbilityFactory.getAbility("DB$ ReplaceDamage | Amount$ 2", shield);
                replace.setActivatingPlayer(p);
                for (String sources : List.of("12", "21", "1Y", "Y1", "Z5", "5Z", "ZY", "YZ", "35", "53", "4I", "D2", "B3", "BH", "5ZY", "13D"))
                {
                    var all = place(q, sources);
                    Card chosen = SpellApiToAi.Converter.get(replace).chooseSingleEntity(p, replace, new CardCollection(all), false, null, null);
                    out.printf("R %s %s%n", sources, indexes(all, List.of(chosen)));
                }
            }
        }
    }
}
