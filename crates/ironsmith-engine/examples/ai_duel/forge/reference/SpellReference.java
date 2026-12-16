// SPDX-License-Identifier: GPL-3.0-or-later
// Probe the willingness and target selection of Forge's actual ability handlers.
import forge.ai.*;
import forge.card.CardType;
import forge.card.mana.ManaCost;
import forge.game.*;
import forge.game.ability.AbilityFactory;
import forge.game.card.*;
import forge.game.phase.PhaseType;
import forge.game.player.*;
import forge.game.zone.ZoneType;
import forge.util.*;
import java.io.PrintWriter;
import java.util.ArrayList;
import java.util.List;
import java.util.Random;

public class SpellReference extends Reference {
    static List<Card> cards(Player p, int n) {
        var cards = new ArrayList<Card>();
        for (int i=0; i<n; i++) cards.add(fixture(p, false, 2, 2, ""));
        return cards;
    }

    static boolean completeCards;
    // Copying a card face down requires a PaperCard with a real front face.
    static List<Card> probeCards(Player p, int n) {
        if (!completeCards) return cards(p,n);
        var rules = forge.card.CardRules.fromScript(List.of("Name:Probe","Types:Creature","ManaCost:3","PT:2/2","Oracle:Probe."));
        var paper = new forge.item.PaperCard(rules, "TST", forge.card.CardRarity.Common);
        var list = new ArrayList<Card>();
        for (int i=0; i<n; i++) list.add(Card.fromPaperCard(paper, p));
        return list;
    }

    static String[] actions = {
        "DealDamage | NumDmg$ 3 | ValidTgts$ Any",
        "Destroy | ValidTgts$ Creature",
        "Draw | NumCards$ 2 | ValidTgts$ Player",
        "Draw | NumCards$ 2",
        "Mill | NumCards$ 3 | ValidTgts$ Player",
        "Discard | NumCards$ 2 | ValidTgts$ Player",
        "GainLife | LifeAmount$ 3 | ValidTgts$ Player",
        "LoseLife | LifeAmount$ 3 | ValidTgts$ Player",
        "Scry | ScryNum$ 2",
        "Surveil | Amount$ 2",
        "DestroyAll | ValidCards$ Creature",
        "DamageAll | NumDmg$ 3 | ValidCards$ Creature",
        "ChangeZone | Origin$ Battlefield | Destination$ Exile | ValidTgts$ Creature",
        "ChangeZone | Origin$ Battlefield | Destination$ Hand | ValidTgts$ Creature",
        "Pump | NumAtt$ +3 | NumDef$ +3 | ValidTgts$ Creature",
        "Tap | ValidTgts$ Creature",
        "Untap | ValidTgts$ Creature",
        "PutCounter | CounterType$ P1P1 | CounterNum$ 1 | ValidTgts$ Creature",
        "PutCounter | CounterType$ M1M1 | CounterNum$ 2 | ValidTgts$ Creature | IsCurse$ True",
        "Pump | NumAtt$ -3 | NumDef$ -3 | ValidTgts$ Creature | IsCurse$ True",
        "Pump | NumAtt$ -3 | NumDef$ +0 | ValidTgts$ Creature | IsCurse$ True",
        "PumpAll | NumAtt$ +2 | NumDef$ +2 | ValidCards$ Creature.YouCtrl",
        "PumpAll | NumAtt$ -2 | NumDef$ -2 | ValidCards$ Creature | IsCurse$ True",
        "GainControl | ValidTgts$ Creature",
        "Sacrifice | SacValid$ Creature | Amount$ 1 | ValidTgts$ Player",
        "Fog",
        "Regenerate | ValidTgts$ Creature",
        "AddTurn | NumTurns$ 1 | ValidTgts$ Player",
        "Poison | Num$ 2 | ValidTgts$ Player",
        "ExchangeLife | ValidTgts$ Opponent",
        "TapAll | ValidCards$ Creature.OppCtrl",
        "UntapAll | ValidCards$ Creature.YouCtrl",
        "Mill | NumCards$ 3 | Defined$ You",
        "Proliferate",
        "ControlPlayer | ValidTgts$ Player",
        "WinsGame | Defined$ You",
        "LosesGame | ValidTgts$ Player",
        "ChangeZone | Origin$ Battlefield | Destination$ Library | LibraryPosition$ 0 | ValidTgts$ Creature",
        "Goad | ValidTgts$ Creature",
        "DestroyAll | ValidCards$ Creature.OppCtrl",
        "Pump | KW$ Flying | ValidTgts$ Creature",
        "Pump | KW$ Indestructible | ValidTgts$ Creature",
        "Pump | KW$ Haste | ValidTgts$ Creature",
        "PutCounterAll | CounterType$ P1P1 | CounterNum$ 1 | ValidCards$ Creature.YouCtrl",
        "Phases | ValidTgts$ Creature",
        "Mana | Produced$ R R R",
        "Discard | Mode$ Hand | ValidTgts$ Player",
        "SetLife | LifeAmount$ 10 | ValidTgts$ Player",
        "ChangeZoneAll | Origin$ Battlefield | Destination$ Exile | ChangeType$ Creature",
        "RemoveCounter | CounterType$ P1P1 | CounterNum$ 1 | ValidTgts$ Creature",
        "PreventDamage | Amount$ 3 | ValidTgts$ Any",
        "DamageAll | NumDmg$ 3 | ValidPlayers$ Player",
        "Dig | DigNum$ 3 | ChangeNum$ 1 | ChangeValid$ Card | DestinationZone$ Hand | DestinationZone2$ Library | LibraryPosition$ -1"
    };
    static void check(int seed, int action, int phase, int hand, int otherHand, int library, int otherLibrary, int life, int otherLife, int size, PrintWriter out) {
        MyRandom.setRandom(new Random(seed));
        var players = List.of(registered("A"), registered("B"));
        var rules = new GameRules(GameType.Constructed);
        var game = new Game(players, rules, new Match(rules, players, "Test"));
        var p = game.getPlayers().get(0);
        var q = game.getPlayers().get(1);
        var ph = new PhaseType[]{PhaseType.MAIN1, PhaseType.MAIN2, PhaseType.MAIN1, PhaseType.COMBAT_BEGIN, PhaseType.END_OF_TURN}[phase];
        game.getPhaseHandler().devModeSet(ph, phase < 2 ? p : q, false, 5);
        if(life != 20) p.setLife(life, null);
        if(otherLife != 20) q.setLife(otherLife, null);
        var source = fixture(p, false, 0, 0, "");
        source.setType(CardType.parse(phase < 2 ? "Sorcery" : "Instant", false));
        source.setManaCost(ManaCost.get(1));
        source.setName("Example");
        if (actions[action].contains("Execute$ DelayedDraw")) {
            source.setSVar("DelayedDraw","DB$ Draw | NumCards$ 1 | Defined$ You");
        }
        var mine = probeCards(p, hand-1);
        mine.add(source);
        p.getZone(ZoneType.Hand).setCards(mine);
        q.getZone(ZoneType.Hand).setCards(probeCards(q, otherHand));
        p.getZone(ZoneType.Library).setCards(probeCards(p, library));
        q.getZone(ZoneType.Library).setCards(probeCards(q, otherLibrary));
        var a = TrickReference.creature(p, 2, "");
        var b = TrickReference.creature(q, size, "");
        a.setSickness(false);
        b.setSickness(false);
        p.getZone(ZoneType.Battlefield).setCards(List.of(a));
        q.getZone(ZoneType.Battlefield).setCards(size == 0 ? List.of() : List.of(b));
        var sa = AbilityFactory.getAbility("SP$ " + actions[action] + " | Cost$ 1 | SpellDescription$ Probe", source);
        sa.setActivatingPlayer(p);
        MyRandom.setRandom(new Random(seed));
        var result = SpellApiToAi.Converter.get(sa).canPlayWithSubs(p, sa);
        var targets = sa.getTargets();
        var target = targets.getFirstTargetedPlayer() == p ? "self"
            : targets.getFirstTargetedPlayer() == q ? "foe"
            : targets.getFirstTargetedCard() == a ? "ally"
            : targets.getFirstTargetedCard() == b ? "enemy" : "-";
        // IronSmith exposes the blighted creature in the selection menu.
        // Forge chooses that same object when the spell resolves.
        if (result.willingToPlay() && sa.getApi() == forge.game.ability.ApiType.Blight) {
            var chosen = SpellApiToAi.Converter.get(sa).chooseSingleEntity(p,sa,List.of(a),false,p,java.util.Map.of());
            if (chosen != a) throw new AssertionError(chosen);
            target = "ally";
        }
        out.printf("%d %d %d %d %d %d %d %d %d %d %s %s%n", seed,action,phase,hand,otherHand,library,otherLibrary,life,otherLife,size,
                   result.willingToPlay() ? "cast" : result.decision().name(), result.willingToPlay() ? target : "-");
    }
    public static void main(String[] args) throws Exception {
        if (args.length > 2) profile = args[2];
        Localizer.getInstance().initialize("en-US", args[0] + "/languages/");
        Lang.createInstance("en-US");
        var empty = java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path = empty.getAbsolutePath();
        if (completeCards) {
            var tokens=java.nio.file.Files.createTempDirectory("forge-tokens");
            tokens.toFile().deleteOnExit();
            String[] scripts={"b_0_0_orc_army"};
            for(String script:scripts){
                var file=script+".txt";
                java.nio.file.Files.copy(java.nio.file.Path.of(args[0],"tokenscripts",file),tokens.resolve(file));
                tokens.resolve(file).toFile().deleteOnExit();
            }
            var edition=java.nio.file.Files.createTempDirectory("forge-edition");
            edition.toFile().deleteOnExit();
            var file="Commander Masters.txt";
            java.nio.file.Files.copy(java.nio.file.Path.of(args[0],"editions",file),edition.resolve(file));
            edition.resolve(file).toFile().deleteOnExit();
            new forge.StaticData(new forge.CardStorageReader(path,null,false),new forge.CardStorageReader(tokens.toString(),null,false),null,null,edition.toString(),path,path,path,"LATEST_ART_ALL_EDITIONS",false,true,false,false);
        } else {
            new forge.StaticData(new forge.CardStorageReader(path, null, false), null, path, path, path, "LATEST_ART_ALL_EDITIONS", false, true);
        }
        AiProfileUtil.loadAllProfiles(args[0] + "/ai/");
        try (var out = new PrintWriter(args[1])) {
            for(int action=0; action<actions.length; action++){
                for(int ph = 0; ph < 5; ph++) {
                    // Vary hand capacity, opponents' cards, danger, library exhaustion,
                    // the availability of profitable targets and the profile's RNG.
                    check(7,action,ph,3,3,12,12,20,20,3,out);
                    check(7,action,ph,1,0,12,12,20,20,0,out);
                    check(7,action,ph,7,7,12,12,2,2,5,out);
                    check(7,action,ph,2,2,4,2,5,3,1,out);
                    check(7,action,ph,7,3,12,12,20,20,2,out);
                    check(7,action,ph,3,3,5,12,20,20,4,out);
                    check(7,action,ph,3,3,12,2,20,20,1,out);
                    check(7,action,ph,3,3,12,12,20,5,0,out);
                    check(7,action,ph,3,3,12,12,3,20,5,out);
                    check(4096,action,ph,3,3,12,12,20,20,3,out);
                }
            }
        }
    }
}
