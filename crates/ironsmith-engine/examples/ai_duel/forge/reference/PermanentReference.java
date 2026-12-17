// SPDX-License-Identifier: GPL-3.0-or-later
// PermanentAi and PermanentCreatureAi decisions for permanent spells with
// multikicker, converge, cast preferences, upkeep costs, dash, blitz, a
// self-sacrifice at the end step, the TwoCopiesAllowed legend exception,
// static toughness changes and Necropotence's life threshold, with
// negative cases for each recognizer (a conditional end step sacrifice,
// Phyrexian Unlife, a plain upkeep life loss) and a noncreature permanent
// that leaves at the end step. PlayMain1
// hints are left out of the scripts so the main phase timing follows the
// card's own keywords.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.keyword.Keyword;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.spellability.SpellAbility;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class PermanentReference extends ControlReference {
    static final List<List<String>> SCRIPTS=List.of(
        List.of("Name:Everflowing Chalice","ManaCost:0","Types:Artifact","K:Multikicker:2",
            "K:etbCounter:CHARGE:XKicked:no Condition:CARDNAME enters with a charge counter on it for each time it was kicked.",
            "A:AB$ Mana | Cost$ T | Produced$ C | Amount$ X | SpellDescription$ Add {C} for each charge counter on CARDNAME.",
            "SVar:X:Count$CardCounters.CHARGE","SVar:XKicked:Count$TimesKicked"),
        List.of("Name:Chamber Sentry","ManaCost:X","Types:Artifact Creature Construct","PT:0/0",
            "K:etbCounter:P1P1:Y:no Condition:CARDNAME enters with a +1/+1 counter on it for each color of mana spent to cast it.",
            "SVar:Y:Count$Converge","SVar:X:Count$xPaid"),
        List.of("Name:Bitterblossom","ManaCost:1 B","Types:Kindred Enchantment Faerie",
            "T:Mode$ Phase | Phase$ Upkeep | ValidPlayer$ You | TriggerZones$ Battlefield | Execute$ TrigLoseLife | TriggerDescription$ At the beginning of your upkeep, you lose 1 life and create a 1/1 black Faerie Rogue creature token with flying.",
            "SVar:TrigLoseLife:DB$ LoseLife | LifeAmount$ 1 | SubAbility$ DBToken",
            "SVar:DBToken:DB$ Token | TokenScript$ b_1_1_faerie_rogue_flying | TokenOwner$ You",
            "SVar:AICastPreference:NeverCastIfLifeBelow$ 4"),
        List.of("Name:Transcendence","ManaCost:3 W W W","Types:Enchantment",
            "R:Event$ GameLoss | ActiveZones$ Battlefield | ValidPlayer$ You | ValidLoseReason$ LifeReachedZero | Layer$ CantHappen | Description$ You don't lose the game for having 0 or less life.",
            "T:Mode$ Always | LifeTotal$ You | LifeAmount$ GE20 | TriggerZones$ Battlefield | Execute$ TrigLoseGame | TriggerDescription$ When you have 20 or more life, you lose the game.",
            "SVar:TrigLoseGame:DB$ LosesGame | Defined$ You",
            "SVar:AICastPreference:NeverCastIfLifeAbove$ 5"),
        List.of("Name:Mass Hysteria","ManaCost:R","Types:Enchantment",
            "S:Mode$ Continuous | Affected$ Creature | AddKeyword$ Haste | Description$ All creatures have haste.",
            "SVar:NonStackingEffect:True","SVar:AICastPreference:MaxControlledGlobally$ 1"),
        List.of("Name:Ball Lightning","ManaCost:R R R","Types:Creature Elemental","PT:6/1","K:Trample","K:Haste",
            "T:Mode$ Phase | Phase$ End of Turn | TriggerZones$ Battlefield | Execute$ TrigSac | TriggerDescription$ At the beginning of the end step, sacrifice CARDNAME.",
            "SVar:TrigSac:DB$ Sacrifice | SacValid$ Self","SVar:EndOfTurnLeavePlay:True"),
        List.of("Name:Flash Lightning","ManaCost:R R R","Types:Creature Elemental","PT:6/1","K:Flash","K:Trample","K:Haste",
            "T:Mode$ Phase | Phase$ End of Turn | TriggerZones$ Battlefield | Execute$ TrigSac | TriggerDescription$ At the beginning of the end step, sacrifice CARDNAME.",
            "SVar:TrigSac:DB$ Sacrifice | SacValid$ Self","SVar:EndOfTurnLeavePlay:True"),
        List.of("Name:Goblin Heelcutter","ManaCost:3 R","Types:Creature Goblin Berserker","PT:3/2","K:Dash:2 R"),
        List.of("Name:Tenacious Underdog","ManaCost:1 B","Types:Creature Human Warrior","PT:3/2","K:Blitz:2 B B PayLife<2>"),
        List.of("Name:Brothers Yamazaki","ManaCost:2 R","Types:Legendary Creature Human Samurai","PT:2/1",
            "S:Mode$ IgnoreLegendRule | ValidCard$ Permanent.namedBrothers Yamazaki | IsPresent$ Permanent.namedBrothers Yamazaki | PresentCompare$ EQ2 | Description$ If there are exactly two permanents named Brothers Yamazaki on the battlefield, the \"legend rule\" doesn't apply to them.",
            "S:Mode$ Continuous | Affected$ Creature.Other+namedBrothers Yamazaki | AddPower$ 2 | AddToughness$ 2 | AddKeyword$ Haste | Description$ Each other creature named Brothers Yamazaki gets +2/+2 and has haste.",
            "SVar:AILegendaryException:TwoCopiesAllowed"),
        List.of("Name:Leech","ManaCost:1","Types:Creature Leech","PT:3/3",
            "T:Mode$ Phase | Phase$ Upkeep | ValidPlayer$ You | TriggerZones$ Battlefield | Execute$ TrigSac | TriggerDescription$ At the beginning of your upkeep, sacrifice CARDNAME unless you pay {2}.",
            "SVar:TrigSac:DB$ Sacrifice | SacValid$ Self | UnlessCost$ 2 | UnlessPayer$ You"),
        List.of("Name:Weakling","ManaCost:1","Types:Creature Human","PT:1/1"),
        List.of("Name:Necropotence","ManaCost:B B B","Types:Enchantment",
            "R:Event$ BeginPhase | ActiveZones$ Battlefield | ValidPlayer$ You | Phase$ Draw | Skip$ True | Description$ Skip your draw step.",
            "A:AB$ ChangeZone | Cost$ PayLife<1> | Defined$ TopOfLibrary | Origin$ Library | Destination$ Exile | ExileFaceDown$ True | SpellDescription$ Exile the top card of your library face down.",
            "SVar:AICastPreference:NeverCastIfLifeBelow$ 7"),
        List.of("Name:Viashino Sandstalker","ManaCost:1 R R","Types:Creature Lizard Warrior","PT:4/2","K:Haste",
            "T:Mode$ Phase | Phase$ End of Turn | TriggerZones$ Battlefield | Execute$ TrigReturn | TriggerDescription$ At the beginning of the end step, return CARDNAME to its owner's hand.",
            "SVar:TrigReturn:DB$ ChangeZone | Defined$ Self | Origin$ Battlefield | Destination$ Hand",
            "SVar:EndOfTurnLeavePlay:True"),
        List.of("Name:Skittish Raider","ManaCost:1 R","Types:Creature Goblin","PT:3/2",
            "T:Mode$ Phase | Phase$ End of Turn | ValidPlayer$ You | TriggerZones$ Battlefield | CheckSVar$ X | SVarCompare$ EQ0 | Execute$ TrigSac | TriggerDescription$ At the beginning of your end step, if you didn't attack with a creature this turn, sacrifice CARDNAME.",
            "SVar:TrigSac:DB$ Sacrifice | SacValid$ Self","SVar:X:Count$AttackersDeclared"),
        List.of("Name:Phyrexian Unlife","ManaCost:2 W","Types:Enchantment",
            "R:Event$ GameLoss | ActiveZones$ Battlefield | ValidPlayer$ You | ValidLoseReason$ LifeReachedZero | Layer$ CantHappen | Description$ You don't lose the game for having 0 or less life."),
        List.of("Name:Grinning Demon","ManaCost:2 B B","Types:Creature Demon","PT:6/6",
            "T:Mode$ Phase | Phase$ Upkeep | ValidPlayer$ You | TriggerZones$ Battlefield | Execute$ TrigLoseLife | TriggerDescription$ At the beginning of your upkeep, you lose 2 life.",
            "SVar:TrigLoseLife:DB$ LoseLife | Defined$ You | LifeAmount$ 2"),
        List.of("Name:Fleeting Boon","ManaCost:1 R","Types:Enchantment",
            "T:Mode$ Phase | Phase$ End of Turn | TriggerZones$ Battlefield | Execute$ TrigSac | TriggerDescription$ At the beginning of the end step, sacrifice CARDNAME.",
            "SVar:TrigSac:DB$ Sacrifice | SacValid$ Self","SVar:EndOfTurnLeavePlay:True"));
    static final List<String> SHRINK=List.of("Name:Summoning","ManaCost:1 B","Types:Enchantment",
        "S:Mode$ Continuous | Affected$ Creature.YouCtrl | AddPower$ -1 | AddToughness$ -1 | Description$ Creatures you control get -1/-1.");
    // Configurations of each card, in the order the Rust test reads them.
    static final int[] CONFIGS={5,7,4,4,3,1,1,4,2,3,4,3,3,1,1,1,2,1};
    static final String[] SENTRY={"","4","44","41","412","4412","01234"};

    static Card make(List<String> script,Player owner){
        var lines=new ArrayList<>(script);
        lines.add("Oracle:Test.");
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),owner);
    }

    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        for(String type:LandReference.names)CardType.Constant.BASIC_TYPES.add(type);
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        PhaseType[] windows={PhaseType.MAIN1,PhaseType.COMBAT_BEGIN,PhaseType.MAIN2,PhaseType.END_OF_TURN};
        try(var out=new PrintWriter(args[1])){
            for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Permanent"));
                game.setAge(GameStage.Play);
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                for(int c=0;c<SCRIPTS.size();c++)for(int cfg=0;cfg<CONFIGS[c];cfg++)
                for(int w=0;w<windows.length;w++)for(int seed=0;seed<4;seed++){
                    var mine=new ArrayList<Card>();
                    var theirs=new ArrayList<Card>();
                    int life=20;
                    var card=make(SCRIPTS.get(c),p);
                    switch(c){
                        case 0 -> {for(int i=0;i<cfg;i++)mine.add(LandReference.land(p,4));}
                        case 1 -> {for(char k:SENTRY[cfg].toCharArray())mine.add(LandReference.land(p,k-'0'));}
                        case 2 -> {life=new int[]{3,4,5,20}[cfg];for(int i=0;i<2;i++)mine.add(LandReference.land(p,2));}
                        case 3 -> {life=new int[]{3,5,6,20}[cfg];for(int i=0;i<6;i++)mine.add(LandReference.land(p,0));}
                        case 4 -> {
                            mine.add(LandReference.land(p,3));
                            if(cfg==1)mine.add(make(SCRIPTS.get(4),p));
                            if(cfg==2)theirs.add(make(SCRIPTS.get(4),q));
                        }
                        case 15 -> {for(int i=0;i<3;i++)mine.add(LandReference.land(p,0));}
                        case 16 -> {life=new int[]{3,20}[cfg];for(int i=0;i<4;i++)mine.add(LandReference.land(p,2));}
                        case 5,6,9,13,14,17 -> {
                            for(int i=0;i<3;i++)mine.add(LandReference.land(p,3));
                            if(c==9)for(int i=0;i<cfg;i++){var other=make(SCRIPTS.get(9),p);other.setSickness(false);mine.add(other);}
                        }
                        case 7 -> {
                            for(int i=0;i<3+cfg%2;i++)mine.add(LandReference.land(p,3));
                            if(cfg>=2)theirs.add(CurveReference.card(q,4));
                        }
                        case 8 -> {
                            for(int i=0;i<4;i++)mine.add(LandReference.land(p,2));
                            if(cfg==1)theirs.add(CurveReference.card(q,4));
                        }
                        case 10 -> {for(int i=0;i<cfg;i++)mine.add(LandReference.land(p,4));}
                        case 12 -> {life=new int[]{6,7,20}[cfg];for(int i=0;i<3;i++)mine.add(LandReference.land(p,2));}
                        default -> {
                            for(int i=0;i<2;i++)mine.add(LandReference.land(p,4));
                            if(cfg==1)mine.add(make(SHRINK,p));
                            if(cfg==2)theirs.add(make(SHRINK,q));
                        }
                    }
                    p.getZone(ZoneType.Battlefield).setCards(mine);
                    q.getZone(ZoneType.Battlefield).setCards(theirs);
                    for(Card t:theirs)t.setSickness(false);
                    p.getZone(ZoneType.Hand).setCards(List.of(card));
                    p.setLife(life,null);
                    q.setLife(20,null);
                    game.getPhaseHandler().devModeSet(windows[w],w==3?q:p,false,7);
                    game.getPhaseHandler().setCombat(null);
                    SpellAbility sa=card.getSpellPermanent();
                    if(c==7)sa=card.getSpellAbilities().stream().filter(SpellAbility::isDash).findFirst().get();
                    if(c==8)sa=card.getSpellAbilities().stream().filter(SpellAbility::isBlitz).findFirst().get();
                    sa.setActivatingPlayer(p);
                    String result="-";
                    if(sa.canCastTiming(p)){
                        MyRandom.setRandom(new Random(seed));
                        var decision=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                        result=decision.willingToPlay()?"cast":decision.decision().name();
                    }
                    Integer x=sa.getXManaCostPaid();
                    int kicks=0;
                    for(var ki:card.getKeywords(Keyword.MULTIKICKER))kicks+=sa.getOptionalKeywordAmount(ki);
                    out.printf("%s %d %d %d %d %s %d %d%n",mode,c,cfg,w,seed,result,x==null?0:x,kicks);
                }
            }
        }
    }
}
