// SPDX-License-Identifier: GPL-3.0-or-later
// AiController.chooseSingleReplacementEffect for life gain and
// PlayerControllerAi.confirmReplacementEffect (aiShouldRun) for dredge
// and AICheckSVar optional replacements.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.keyword.Keyword;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.replacement.ReplacementEffect;
import forge.game.replacement.ReplacementType;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class ReplacementReference extends ControlReference {
    static final Map<Character,List<String>> SCRIPTS=Map.ofEntries(
        Map.entry('R',List.of("Name:Rhox Faithmender","ManaCost:3 W","Types:Creature Rhino Monk","PT:1/5",
            "R:Event$ GainLife | ActiveZones$ Battlefield | ValidPlayer$ You | ReplaceWith$ GainDouble | AILogic$ DoubleLife | Description$ If you would gain life, you gain twice that much life instead.",
            "SVar:GainDouble:DB$ ReplaceEffect | VarName$ LifeGained | VarValue$ X","SVar:X:ReplaceCount$LifeGained/Twice")),
        Map.entry('H',List.of("Name:Leyline of Hope","ManaCost:2 W W","Types:Enchantment",
            "R:Event$ GainLife | ActiveZones$ Battlefield | ValidPlayer$ You | ReplaceWith$ GainLife | AILogic$ DoubleLife | Description$ If you would gain life, you gain that much life plus 1 instead.",
            "SVar:GainLife:DB$ ReplaceEffect | VarName$ LifeGained | VarValue$ X","SVar:X:ReplaceCount$LifeGained/Plus.1")),
        Map.entry('T',List.of("Name:Tainted Remedy","ManaCost:2 B","Types:Enchantment",
            "R:Event$ GainLife | ActiveZones$ Battlefield | ValidPlayer$ Opponent | ReplaceWith$ RLoseLife | AILogic$ LoseLife | Description$ If an opponent would gain life, that player loses that much life instead.",
            "SVar:RLoseLife:DB$ LoseLife | LifeAmount$ X | Defined$ ReplacedPlayer","SVar:X:ReplaceCount$LifeGained")),
        Map.entry('G',List.of("Name:Rain of Gore","ManaCost:B R","Types:Enchantment",
            "R:Event$ GainLife | ActiveZones$ Battlefield | ValidSource$ SpellAbility | SourceController$ True | AILogic$ LoseLife | ReplaceWith$ RLoseLife | Description$ If a spell or ability would cause its controller to gain life, that player loses that much life instead.",
            "SVar:RLoseLife:DB$ LoseLife | LifeAmount$ X | Defined$ ReplacedPlayer","SVar:X:ReplaceCount$LifeGained")),
        Map.entry('L',List.of("Name:Lich","ManaCost:B B B B","Types:Enchantment",
            "R:Event$ GainLife | ActiveZones$ Battlefield | ValidPlayer$ You | AILogic$ LichDraw | ReplaceWith$ Draw | Description$ If you would gain life, draw that many cards instead.",
            "SVar:Draw:DB$ Draw | Defined$ You | NumCards$ X","SVar:X:ReplaceCount$LifeGained")),
        Map.entry('N',List.of("Name:Nefarious Lich","ManaCost:B B B B","Types:Enchantment",
            "R:Event$ GainLife | ActiveZones$ Battlefield | ValidPlayer$ You | AILogic$ LichDraw | ReplaceWith$ Draw | Description$ If you would gain life, draw that many cards instead.",
            "SVar:Draw:DB$ Draw | Defined$ You | NumCards$ Y","SVar:Y:ReplaceCount$LifeGained")),
        Map.entry('V',List.of("Name:Sulfuric Vortex","ManaCost:1 R R","Types:Enchantment",
            "R:Event$ GainLife | ActiveZones$ Battlefield | Prevent$ True | AILogic$ NoLife | Description$ If a player would gain life, that player gains no life instead.")),
        Map.entry('D',List.of("Name:Golgari Thug","ManaCost:1 B","Types:Creature Human Warrior","PT:1/1","K:Dredge:4")),
        Map.entry('M',List.of("Name:Laboratory Maniac","ManaCost:2 U","Types:Creature Human Wizard","PT:2/2",
            "R:Event$ Draw | ActiveZones$ Battlefield | ValidPlayer$ You | ReplaceWith$ Win | CheckSVar$ X | SVarCompare$ EQ0 | AILogic$ ALWAYS | Description$ If you would draw a card while your library has no cards in it, you win the game instead.",
            "SVar:Win:DB$ WinsGame | Defined$ You","SVar:X:Count$ValidLibrary Card.YouOwn")),
        Map.entry('O',List.of("Name:Obstinate Familiar","ManaCost:R","Types:Creature Lizard","PT:1/1",
            "R:Event$ Draw | ActiveZones$ Battlefield | ValidPlayer$ You | Optional$ True | Prevent$ True | AICheckSVar$ AIHandling | AISVarCompare$ EQ0 | Description$ If you would draw a card, you may skip that draw instead.",
            "SVar:AIHandling:Count$ValidLibrary Card.YouOwn")));


    static Card card(Player owner,char k){
        var lines=new ArrayList<>(SCRIPTS.get(k));
        lines.add("Oracle:Test.");
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),owner);
    }

    static ReplacementEffect effect(Card c){
        return c.getReplacementEffects().iterator().next();
    }

    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        CardType.Constant.BASIC_TYPES.add("Forest");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        // Ordered GainLife choices: every ordered pair and some triples.
        var combos=new ArrayList<String>();
        String gains="RHTGLNV";
        for(char a:gains.toCharArray())for(char b:gains.toCharArray())if(a!=b)combos.add(""+a+b);
        combos.addAll(List.of("RTL","LTR","RLV","VLR","HRL","LHR","GTR","RGT","NLR","RNL","HRN","TLVR","RHGN"));
        try(var out=new PrintWriter(args[1])){
            for(String mode:List.of("Default","Cautious","Reckless","Experimental"))
            for(int seed=0;seed<4;seed++){
                profile=mode;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Replacement"));
                game.setAge(GameStage.Play);
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                game.getPhaseHandler().devModeSet(PhaseType.DRAW,p,false,6);
                var ai=(PlayerControllerAi)p.getController();
                for(String combo:combos){
                    var mine=new ArrayList<Card>();
                    var theirs=new ArrayList<Card>();
                    var list=new ArrayList<ReplacementEffect>();
                    for(char k:combo.toCharArray()){
                        // Tainted Remedy affects its controller's opponents.
                        var c=card(k=='T'?q:p,k);
                        (k=='T'?theirs:mine).add(c);
                        list.add(effect(c));
                    }
                    p.getZone(ZoneType.Battlefield).setCards(mine);
                    q.getZone(ZoneType.Battlefield).setCards(theirs);
                    MyRandom.setRandom(new Random(seed));
                    // The AI removes the filtered effects from the list it is given.
                    var chosen=ai.chooseSingleReplacementEffect(new ArrayList<>(list));
                    out.printf("G %s %d %s %d%n",mode,seed,combo,list.indexOf(chosen));
                }
                p.getZone(ZoneType.Battlefield).setCards(List.of());
                q.getZone(ZoneType.Battlefield).setCards(List.of());
                // Dredge: library size, Laboratory Maniac, a creature worth returning.
                for(int library:new int[]{0,5,8,9,40})
                for(int maniac=0;maniac<2;maniac++)
                for(int yard=0;yard<2;yard++){
                    var thug=card(p,'D');
                    var grave=new ArrayList<Card>(List.of(thug));
                    if(yard==1)grave.add(CurveReference.card(p,6));
                    p.getZone(ZoneType.Graveyard).setCards(grave);
                    var lib=new ArrayList<Card>();
                    for(int i=0;i<library;i++)lib.add(CurveReference.card(p,2));
                    p.getZone(ZoneType.Library).setCards(lib);
                    p.getZone(ZoneType.Battlefield).setCards(maniac==1?List.of(card(p,'M')):List.of());
                    var re=thug.getReplacementEffects().stream().filter(x->x.isKeyword(Keyword.DREDGE)).findFirst().get();
                    MyRandom.setRandom(new Random(seed));
                    boolean apply=ai.confirmReplacementEffect(re,re.getOverridingAbility(),p,"Dredge?");
                    out.printf("D %s %d %d %d %d %d%n",mode,seed,library,maniac,yard,apply?1:0);
                }
                p.getZone(ZoneType.Graveyard).setCards(List.of());
                // Obstinate Familiar: AICheckSVar on the library count.
                for(int library:new int[]{0,1,5}){
                    var familiar=card(p,'O');
                    p.getZone(ZoneType.Battlefield).setCards(List.of(familiar));
                    var lib=new ArrayList<Card>();
                    for(int i=0;i<library;i++)lib.add(CurveReference.card(p,2));
                    p.getZone(ZoneType.Library).setCards(lib);
                    var re=effect(familiar);
                    MyRandom.setRandom(new Random(seed));
                    boolean apply=ai.confirmReplacementEffect(re,re.getOverridingAbility(),p,"Skip?");
                    out.printf("O %s %d %d %d%n",mode,seed,library,apply?1:0);
                }
                // Draw replacements: a game win comes first, otherwise the first.
                for(String combo:List.of("DO","OD","DM","MD","OM","MO","DMO","ODM")){
                    var list=new ArrayList<ReplacementEffect>();
                    var field=new ArrayList<Card>();
                    var grave=new ArrayList<Card>();
                    for(char k:combo.toCharArray()){
                        var c=card(p,k);
                        (k=='D'?grave:field).add(c);
                        list.add(c.getReplacementEffects().stream().filter(x->x.getMode()==ReplacementType.Draw).findFirst().get());
                    }
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    p.getZone(ZoneType.Graveyard).setCards(grave);
                    MyRandom.setRandom(new Random(seed));
                    var chosen=ai.chooseSingleReplacementEffect(new ArrayList<>(list));
                    out.printf("W %s %d %s %d%n",mode,seed,combo,list.indexOf(chosen));
                }
            }
        }
    }
}
