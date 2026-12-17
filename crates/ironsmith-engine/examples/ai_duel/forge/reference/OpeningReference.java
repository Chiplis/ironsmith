// SPDX-License-Identifier: GPL-3.0-or-later
// Opening-hand actions (AiController.chooseSaToActivateFromOpeningHand),
// the Urza piece preference of ComputerUtilCard.getBestLandAI, the
// legendary-land filter of AiController.filterLandsToPlay and the Living End
// mode of AiController.chooseSpellAbilityToPlayFromList and scoreHand.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.ability.AbilityFactory;
import forge.game.card.Card;
import forge.game.card.CardCollection;
import forge.game.keyword.KeywordInterface;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.spellability.SpellAbility;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class OpeningReference extends ControlReference {
    static final Map<Character,List<String>> SCRIPTS=new HashMap<>();
    static{
        SCRIPTS.put('V',List.of("Name:Leyline of the Void","ManaCost:2 B B","Types:Enchantment",
            "K:MayEffectFromOpeningHand:FromHand",
            "SVar:FromHand:DB$ ChangeZone | Defined$ Self | Origin$ Hand | Destination$ Battlefield | SpellDescription$ If CARDNAME is in your opening hand, you may begin the game with it on the battlefield.",
            "R:Event$ Moved | ActiveZones$ Battlefield | Destination$ Graveyard | ValidCard$ Card.!token+OppOwn | ReplaceWith$ Exile | Description$ If a card would be put into an opponent's graveyard from anywhere, exile it instead.",
            "SVar:Exile:DB$ ChangeZone | Hidden$ True | Origin$ All | Destination$ Exile | Defined$ ReplacedCard",
            "SVar:NonStackingEffect:True",
            "Oracle:Leyline."));
        SCRIPTS.put('S',List.of("Name:Leyline of Singularity","ManaCost:2 U U","Types:Enchantment",
            "K:MayEffectFromOpeningHand:FromHand",
            "SVar:FromHand:DB$ ChangeZone | Defined$ Self | Origin$ Hand | Destination$ Battlefield | SpellDescription$ If CARDNAME is in your opening hand, you may begin the game with it on the battlefield.",
            "S:Mode$ Continuous | Affected$ Permanent.nonLand | AddType$ Legendary | Description$ All nonland permanents are legendary.",
            "Oracle:Leyline."));
        SCRIPTS.put('G',List.of("Name:Gemstone Caverns","ManaCost:no cost","Types:Legendary Land",
            "K:MayEffectFromOpeningHand:FromOpeningHand:!PlayFirst",
            "SVar:FromOpeningHand:DB$ ChangeZone | Defined$ Self | Origin$ Hand | Destination$ Battlefield | SubAbility$ LuckCounter | SpellDescription$ Begin.",
            "SVar:LuckCounter:DB$ PutCounter | CounterType$ LUCK | CounterNum$ 1 | Defined$ Self | SubAbility$ ExileFromHand",
            "SVar:ExileFromHand:DB$ ChangeZone | Origin$ Hand | Destination$ Exile | ChangeType$ Card | ChangeNum$ 1 | Mandatory$ True | SpellDescription$ If you do, exile a card from your hand.",
            "A:AB$ Mana | Cost$ T | Produced$ C | ConditionCheckSVar$ CheckCounter | ConditionSVarCompare$ EQ0 | SubAbility$ DBMana | SpellDescription$ Add {C}.",
            "SVar:DBMana:DB$ Mana | Produced$ Any | ConditionCheckSVar$ CheckCounter | ConditionSVarCompare$ GE1",
            "SVar:CheckCounter:Count$CardCounters.LUCK",
            "Oracle:Caverns."));
        SCRIPTS.put('C',List.of("Name:Chancellor of the Annex","ManaCost:4 W W W","Types:Creature Phyrexian Angel","PT:5/6",
            "K:Flying","K:MayEffectFromOpeningHand:RevealCard",
            "SVar:RevealCard:DB$ Reveal | RevealDefined$ Self | SubAbility$ DBEffect | SpellDescription$ Reveal.",
            "SVar:DBEffect:DB$ Effect | Triggers$ TrigCounter | EffectOwner$ Opponent | Duration$ Permanent",
            "SVar:TrigCounter:Mode$ SpellCast | ValidCard$ Card | ValidActivatingPlayer$ You | Execute$ TrigCounterSpell | OneOff$ True | TriggerZones$ Command | TriggerDescription$ Counter.",
            "SVar:TrigCounterSpell:DB$ Counter | Defined$ TriggeredSpellAbility | UnlessCost$ 1 | UnlessPayer$ You",
            "T:Mode$ SpellCast | ValidCard$ Card | ValidActivatingPlayer$ Opponent | Execute$ CounterSpellOpp | TriggerZones$ Battlefield | TriggerDescription$ Counter.",
            "SVar:CounterSpellOpp:DB$ Counter | Defined$ TriggeredSpellAbility | UnlessCost$ 1 | UnlessPayer$ TriggeredActivator",
            "Oracle:Chancellor."));
        SCRIPTS.put('F',List.of("Name:Forest","ManaCost:no cost","Types:Basic Land Forest","Oracle:"));
        SCRIPTS.put('M',List.of("Name:Urza's Mine","ManaCost:no cost","Types:Land Urza's Mine",
            "A:AB$ Mana | Cost$ T | Produced$ C | Amount$ UrzaAmount | SpellDescription$ Add {C}.",
            "SVar:UrzaAmount:Count$UrzaLands.2.1","Oracle:Mine."));
        SCRIPTS.put('T',List.of("Name:Urza's Tower","ManaCost:no cost","Types:Land Urza's Tower",
            "A:AB$ Mana | Cost$ T | Produced$ C | Amount$ UrzaAmount | SpellDescription$ Add {C}.",
            "SVar:UrzaAmount:Count$UrzaLands.3.1","Oracle:Tower."));
        SCRIPTS.put('P',List.of("Name:Urza's Power Plant","ManaCost:no cost","Types:Land Urza's Power-Plant",
            "A:AB$ Mana | Cost$ T | Produced$ C | Amount$ UrzaAmount | SpellDescription$ Add {C}.",
            "SVar:UrzaAmount:Count$UrzaLands.2.1","Oracle:Plant."));
        SCRIPTS.put('X',List.of("Name:Probe Vista","ManaCost:no cost","Types:Land",
            "A:AB$ Mana | Cost$ T | Produced$ C | SpellDescription$ Add {C}.","Oracle:Vista."));
        SCRIPTS.put('N',List.of("Name:Probe Legend","ManaCost:no cost","Types:Legendary Land",
            "A:AB$ Mana | Cost$ T | Produced$ G | SpellDescription$ Add {G}.","Oracle:Legend."));
        SCRIPTS.put('K',List.of("Name:Flagstones of Trokair","ManaCost:no cost","Types:Legendary Land",
            "A:AB$ Mana | Cost$ T | Produced$ W | SpellDescription$ Add {W}.",
            "T:Mode$ ChangesZone | Origin$ Battlefield | Destination$ Graveyard | ValidCard$ Card.Self | Execute$ TrigChange | OptionalDecider$ TriggeredCardController | TriggerDescription$ Search.",
            "SVar:TrigChange:DB$ ChangeZone | Origin$ Library | Destination$ Battlefield | Tapped$ True | ChangeType$ Card.Plains | ChangeNum$ 1 | ShuffleNonMandatory$ True",
            "SVar:SacMe:3","Oracle:Flagstones."));
        SCRIPTS.put('L',List.of("Name:Living End","ManaCost:no cost","Colors:black","Types:Sorcery",
            "K:Suspend:3:2 B B",
            "A:SP$ ChangeZoneAll | ChangeType$ Creature | Origin$ Graveyard | Destination$ Exile | RememberChanged$ True | AILogic$ LivingDeath | SubAbility$ SacAll | SpellDescription$ Living End.",
            "SVar:SacAll:DB$ SacrificeAll | ValidCards$ Creature | SubAbility$ ReturnAll",
            "SVar:ReturnAll:DB$ ChangeZoneAll | Origin$ Exile | Destination$ Battlefield | ChangeType$ Card.IsRemembered | SubAbility$ DBCleanup",
            "SVar:DBCleanup:DB$ Cleanup | ClearRemembered$ True",
            "SVar:IsReanimatorCard:TRUE","Oracle:Living End."));
        SCRIPTS.put('W',List.of("Name:Probe Wraith","ManaCost:3 B B","Types:Creature Wraith","PT:3/4",
            "K:Cycling:PayLife<2>","Oracle:Wraith."));
        SCRIPTS.put('Y',List.of("Name:Probe Cycler","ManaCost:4 G","Types:Creature Beast","PT:4/4",
            "K:Cycling:1","Oracle:Cycler."));
        SCRIPTS.put('O',List.of("Name:Probe Outburst","ManaCost:2 G","Types:Instant",
            "A:SP$ PumpAll | ValidCards$ Creature.YouCtrl | NumAtt$ +1 | SpellDescription$ Pump.",
            "K:Cascade","Oracle:Outburst."));
        SCRIPTS.put('A',List.of("Name:Probe Agent","ManaCost:2 G","Types:Creature Human Rogue","PT:2/2",
            "K:Cascade","Oracle:Agent."));
        SCRIPTS.put('2',List.of("Name:Probe Bear","ManaCost:1 G","Types:Creature Bear","PT:2/2","Oracle:Bear."));
        SCRIPTS.put('5',List.of("Name:Probe Giant","ManaCost:5","Types:Creature Giant","PT:5/5","Oracle:Giant."));
        SCRIPTS.put('3',List.of("Name:Probe Filler","ManaCost:3","Types:Creature","PT:3/3","Oracle:Filler."));
    }
    static Card make(Player p,char k){
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(SCRIPTS.get(k)),"TST",CardRarity.Common),p);
    }
    static List<Card> cards(Player p,String group){
        var out=new ArrayList<Card>();
        for(char k:group.toCharArray())if(k!='-')out.add(make(p,k));
        return out;
    }
    static AiController ai(Player p){
        return ((PlayerControllerAi)p.getController()).getAi();
    }
    static Game game(){
        var entries=List.of(registered("A"),registered("B"));
        var rules=new GameRules(GameType.Constructed);
        return new Game(entries,rules,new Match(rules,entries,"Opening"));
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
        var profiles=List.of("Default","Cautious","Reckless","Experimental");
        try(var out=new PrintWriter(args[1])){
            // Opening-hand actions, as collected by GameAction.runOpeningHandActions.
            for(String mode:profiles)for(int seed=0;seed<4;seed++)
            for(String hand:List.of("V","VV","S","SS","G","GG","C","CC","F","VS","SVS","GV","GGV","VCG","VVSGC","GVSSC","SGVCGF","CGSVVS","FVGSF","GSV"))
            for(int first=0;first<2;first++){
                profile=mode;
                var game=game();
                var p=game.getPlayers().get(0);
                var held=cards(p,hand);
                p.getZone(ZoneType.Hand).setCards(held);
                var usable=new ArrayList<SpellAbility>();
                for(Card c:held)for(KeywordInterface inst:c.getKeywords()){
                    String kw=inst.getOriginal();
                    if(!kw.startsWith("MayEffectFromOpeningHand"))continue;
                    String[] split=kw.split(":");
                    if(split.length>2&&split[2].equalsIgnoreCase("!PlayFirst")&&first==1)continue;
                    var effect=AbilityFactory.getAbility(c.getSVar(split[1]),c);
                    effect.setActivatingPlayer(p);
                    usable.add(effect);
                }
                MyRandom.setRandom(new Random(seed));
                var chosen=usable.isEmpty()?List.<SpellAbility>of():ai(p).chooseSaToActivateFromOpeningHand(usable);
                var order=new StringBuilder();
                for(var sa:chosen)order.append(held.indexOf(sa.getHostCard()));
                out.printf("O %s %d %s %d %s%n",mode,seed,hand,first,order.length()==0?"-":order);
            }
            // getBestLandAI over a library search: missing Urza pieces first.
            for(int seed=0;seed<4;seed++)
            for(String list:List.of("MTP","PTM","TP","PM","M","XMF","XF","XTP","FP","FX","TXM","PXF"))
            for(String have:List.of("-","M","T","P","MT","MP","TP","MTP","FX")){
                var game=game();
                var p=game.getPlayers().get(0);
                var avail=cards(p,have);
                p.getZone(ZoneType.Battlefield).setCards(avail.isEmpty()?List.of():avail.subList(0,1));
                p.getZone(ZoneType.Hand).setCards(avail.size()<2?List.of():avail.subList(1,avail.size()));
                var options=cards(p,list);
                p.getZone(ZoneType.Library).setCards(options);
                MyRandom.setRandom(new Random(seed));
                var best=ComputerUtilCard.getBestLandAI(options);
                out.printf("U %d %s %s %d%n",seed,list,have,options.indexOf(best));
            }
            // AiController.filterLandsToPlay: a legendary land already in play.
            for(String mode:profiles)for(int seed=0;seed<4;seed++)
            for(String mine:List.of("-","F","N","K","NF","FF"))
            for(String theirs:List.of("-","N"))
            for(String hand:List.of("N","NF","FN","K","KF","NK"))
            for(int phase=1;phase<=2;phase++){
                profile=mode;
                var game=game();
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                p.getZone(ZoneType.Battlefield).setCards(cards(p,mine));
                q.getZone(ZoneType.Battlefield).setCards(cards(q,theirs));
                var held=cards(p,hand);
                p.getZone(ZoneType.Hand).setCards(held);
                game.getPhaseHandler().devModeSet(phase==1?PhaseType.MAIN1:PhaseType.MAIN2,p,false,mine.length()*2+1);
                MyRandom.setRandom(new Random(seed));
                var choice=ai(p).chooseSpellAbilityToPlay();
                String action=choice==null||choice.isEmpty()?"-":String.valueOf(held.indexOf(choice.get(0).getHostCard()));
                out.printf("N %s %d %s %s %s %d %s%n",mode,seed,mine,theirs,hand,phase,action);
            }
            // Living End turns.
            for(String mode:profiles)for(int seed=0;seed<4;seed++)
            for(int grave:new int[]{0,2,4,5,6})
            for(int board:new int[]{0,4})
            for(String library:List.of("9L","12L","12-"))
            for(int life:new int[]{3,6,20})
            for(String hand:List.of("W","Y","O","A","WO","AOY"))
            for(String theirs:List.of("-","55")){
                profile=mode;
                var game=game();
                game.setAge(GameStage.Play);
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,7);
                var field=cards(p,"FFF");
                for(int i=0;i<board;i++)field.add(make(p,'2'));
                for(var c:field)c.setSickness(false);
                p.getZone(ZoneType.Battlefield).setCards(field);
                var enemies=cards(q,theirs);
                for(var c:enemies)c.setSickness(false);
                q.getZone(ZoneType.Battlefield).setCards(enemies);
                var dead=new ArrayList<Card>();
                for(int i=0;i<grave;i++)dead.add(make(p,'3'));
                p.getZone(ZoneType.Graveyard).setCards(dead);
                int size=Integer.parseInt(library.substring(0,library.length()-1));
                var lib=new ArrayList<Card>();
                if(library.endsWith("L"))lib.add(make(p,'L'));
                while(lib.size()<size)lib.add(make(p,'F'));
                p.getZone(ZoneType.Library).setCards(lib);
                p.setLife(life,null);
                var held=cards(p,hand);
                p.getZone(ZoneType.Hand).setCards(held);
                MyRandom.setRandom(new Random(seed));
                var choice=ai(p).chooseSpellAbilityToPlay();
                String action="-";
                if(choice!=null&&!choice.isEmpty()){
                    var sa=choice.get(0);
                    int at=held.indexOf(sa.getHostCard());
                    action=at<0?"?":at+(sa.isCycling()?"c":"s");
                }
                out.printf("E %s %d %d %d %s %d %s %s %s%n",mode,seed,grave,board,library,life,hand,theirs,action);
            }
            // ComputerUtil.scoreHand with Living End in hand.
            var pool=new ArrayList<Card>();
            for(String mode:profiles){
                profile=mode;
                var game=game();
                var p=game.getPlayers().get(0);
                for(int lands:new int[]{4,13,20}){
                    var lib=new ArrayList<Card>();
                    for(int i=0;i<32;i++)lib.add(make(p,i<lands?'F':'3'));
                    p.getZone(ZoneType.Library).setCards(lib);
                    for(int size=4;size<=7;size++)for(int ends=0;ends<=2;ends++)for(int returned=0;returned<=1;returned++){
                        out.printf("M %s %d %d %d %d ",mode,lands,size,ends,returned);
                        for(int l=0;l+ends<=size;l++){
                            var hand=new CardCollection();
                            for(int i=0;i<size;i++)hand.add(make(p,i<l?'F':i<l+ends?'L':'3'));
                            out.print(ComputerUtil.scoreHand(hand,p,returned)<=0?"1":"0");
                        }
                        out.println();
                    }
                }
            }
        }
    }
}
