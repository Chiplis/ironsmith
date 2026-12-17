// SPDX-License-Identifier: GPL-3.0-or-later
// ScryAi, SurveilAi, DigAi and DigUntilAi decisions with the pinned card
// scripts: tap, mana, sacrifice and life costs, BestOpportunity, the
// planeswalker exception, X at the maximum payable, PayX, DigForCreature,
// DontMillSelf and OathOfDruids.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.ability.ApiType;
import forge.game.card.Card;
import forge.game.card.CounterEnumType;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.spellability.SpellAbility;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.*;

public class DigScryReference extends ControlReference {
    static String res;
    // The first float of seeds 0 to 3 is about 0.73, above both random
    // gates. These seeds draw 0.73, 0.09, 0.36 and 0.54 first.
    static final int[] SEEDS={0,5000,12345,99999};

    static Card script(Player p,String file)throws Exception{
        var lines=Files.readAllLines(Path.of(res,"cardsfolder",file.substring(0,1),file+".txt"));
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),p);
    }

    static Card synthetic(Player p,String... lines){
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of(lines)),"TST",CardRarity.Common),p);
    }

    // Scry and surveil sources. Battlefield sources use their first
    // activated ability of the named API.
    static final String[] SCRY={"crystal_ball","sigiled_starfish","glimmer_of_genius","omen_of_the_sea",
        "Reason","ral_storm_conduit","ScryX","doom_whisperer","rune_sealed_wall","otherworldly_gaze","taigams_scheming"};
    static final boolean[] SCRY_FIELD={true,true,false,true,false,true,false,true,true,false,false};
    static final boolean[] SCRY_SORCERY={false,false,false,false,true,true,true,false,false,false,true};
    static PhaseType[] WINDOWS;

    static Card source(Player p,String name)throws Exception{
        return switch(name){
            case "Reason"->synthetic(p,"Name:Reason","ManaCost:U","Types:Sorcery",
                "A:SP$ Scry | ScryNum$ 3 | SpellDescription$ Scry 3.","Oracle:Scry 3.");
            case "ScryX"->synthetic(p,"Name:Foresight","ManaCost:X U","Types:Sorcery",
                "A:SP$ Scry | ScryNum$ X | SpellDescription$ Scry X.","SVar:X:Count$xPaid","Oracle:Scry X.");
            default->script(p,name);
        };
    }

    static SpellAbility ability(Card c,ApiType api){
        for(var sa:c.getSpellAbilities()){
            if(sa.getApi()==api)return sa;
        }
        throw new AssertionError(c.getName()+" "+api);
    }

    static Card handCard(Player p,int kind){
        return switch(kind){
            case 1->synthetic(p,"Name:Bear","ManaCost:1 U","Types:Creature Bear","PT:2/2","Oracle:");
            case 2->synthetic(p,"Name:Giant","ManaCost:7 U U","Types:Creature Giant","PT:9/9","Oracle:");
            default->synthetic(p,"Name:Opt","ManaCost:U","Types:Instant",
                "A:SP$ Scry | ScryNum$ 1 | SubAbility$ DBDraw | SpellDescription$ Scry 1. Draw a card.",
                "SVar:DBDraw:DB$ Draw | NumCards$ 1","Oracle:Scry 1.\nDraw a card.");
        };
    }

    static Game game(){
        var entries=List.of(registered("A"),registered("B"));
        var rules=new GameRules(GameType.Constructed);
        var game=new Game(entries,rules,new Match(rules,entries,"DigScry"));
        game.setAge(GameStage.Play);
        return game;
    }

    static List<Card> lands(Player p,int land,int n){
        var list=new ArrayList<Card>();
        for(int i=0;i<n;i++)list.add(LandReference.land(p,land));
        return list;
    }

    static String scry(int card,int window,int hand,int life,int lands,int library,int seed)throws Exception{
        var game=game();
        var p=game.getPlayers().get(0);
        var q=game.getPlayers().get(1);
        game.getPhaseHandler().devModeSet(WINDOWS[window],window<3?p:q,false,6);
        p.setLife(life,null);
        var host=source(p,SCRY[card]);
        var field=new ArrayList<Card>(lands(p,1,lands));
        var held=new ArrayList<Card>();
        if(SCRY_FIELD[card]){
            field.add(host);
            host.setSickness(false);
            if(card==5)host.setCounters(CounterEnumType.LOYALTY,4);
        }else held.add(host);
        if(hand>0)held.add(handCard(p,hand));
        p.getZone(ZoneType.Battlefield).setCards(field);
        p.getZone(ZoneType.Hand).setCards(held);
        p.getZone(ZoneType.Library).setCards(SpellReference.cards(p,library));
        q.getZone(ZoneType.Library).setCards(SpellReference.cards(q,20));
        var api=card>=7?ApiType.Surveil:ApiType.Scry;
        var sa=ability(host,api);
        sa.setActivatingPlayer(p);
        MyRandom.setRandom(new Random(seed));
        var decision=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
        boolean play=decision.willingToPlay();
        Integer x=sa.getRootAbility().getXManaCostPaid();
        return (play?1:0)+" "+(play&&x!=null?x:-1)+" "+MyRandom.getRandom().nextInt(100);
    }

    static final String[] DIG={"lead_the_stampede","genesis_wave","kaylas_reconstruction","vivien_champion_of_the_wilds"};

    static String dig(int card,int window,int lands,int library,int seed)throws Exception{
        var game=game();
        var p=game.getPlayers().get(0);
        var q=game.getPlayers().get(1);
        game.getPhaseHandler().devModeSet(WINDOWS[window],p,false,6);
        var host=script(p,DIG[card]);
        var field=new ArrayList<Card>(lands(p,card==2?0:4,lands));
        var held=new ArrayList<Card>(SpellReference.cards(p,2));
        if(card==3){
            field.add(host);
            host.setCounters(CounterEnumType.LOYALTY,4);
        }else held.add(host);
        p.getZone(ZoneType.Battlefield).setCards(field);
        p.getZone(ZoneType.Hand).setCards(held);
        p.getZone(ZoneType.Library).setCards(SpellReference.cards(p,library));
        q.getZone(ZoneType.Library).setCards(SpellReference.cards(q,20));
        var sa=ability(host,ApiType.Dig);
        sa.setActivatingPlayer(p);
        MyRandom.setRandom(new Random(seed));
        boolean play=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
        Integer x=sa.getRootAbility().getXManaCostPaid();
        return (play?1:0)+" "+(play&&x!=null?x:-1)+" "+MyRandom.getRandom().nextInt(100);
    }

    // Cards exiled by Vivien's -2: creatures, a Forest, an instant, an
    // artifact and an enchantment.
    static Card dug(Player p,char k){
        return switch(k){
            case 'c'->synthetic(p,"Name:Cub","ManaCost:1 G","Types:Creature Bear","PT:2/2","Oracle:");
            case 'C'->synthetic(p,"Name:Brute","ManaCost:3 G","Types:Creature Beast","PT:4/4","Oracle:");
            case 'f'->synthetic(p,"Name:Hawk","ManaCost:2 W","Types:Creature Bird","PT:1/1","K:Flying","Oracle:Flying");
            case 'L'->LandReference.land(p,4);
            case 'i'->synthetic(p,"Name:Shock","ManaCost:R","Types:Instant",
                "A:SP$ DealDamage | ValidTgts$ Any | NumDmg$ 2 | SpellDescription$ Shock deals 2 damage to any target.",
                "Oracle:Shock deals 2 damage to any target.");
            case 'a'->synthetic(p,"Name:Relic","ManaCost:3","Types:Artifact","Oracle:");
            default->synthetic(p,"Name:Charm","ManaCost:4 W","Types:Enchantment","Oracle:");
        };
    }

    public static void main(String[] args)throws Exception{
        res=args[0];
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        WINDOWS=new PhaseType[]{PhaseType.UPKEEP,PhaseType.MAIN1,PhaseType.MAIN2,PhaseType.END_OF_TURN,PhaseType.MAIN1};
        Lang.createInstance("en-US");
        for(String type:LandReference.names) CardType.Constant.BASIC_TYPES.add(type);
        CardType.Constant.CREATURE_TYPES.addAll(List.of("Starfish","Wall","Nightmare","Demon","Human","Druid","Bear","Giant","Beast","Bird"));
        CardType.Constant.WALKER_TYPES.addAll(List.of("Ral","Vivien"));
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        try(var out=new PrintWriter(args[1])){
            for(String mode:List.of("Default","Cautious","Experimental","Reckless")){
                profile=mode;
                for(int seed:SEEDS)
                for(int card=0;card<SCRY.length;card++)
                for(int window=0;window<WINDOWS.length;window++){
                    if(SCRY_SORCERY[card]&&window!=1&&window!=2)continue;
                    boolean best=card==2||card==3;
                    for(int hand=0;hand<(best?4:1);hand++)
                    for(int life:card==7?new int[]{4,10,14,20}:new int[]{20})
                    for(int lands:card==6?new int[]{1,2,4}:new int[]{4})
                    for(int library:hand==0&&life==20?new int[]{0,20}:new int[]{20})
                        out.printf("S %s %d %d %d %d %d %d %d %s%n",mode,seed,card,window,hand,life,lands,library,
                            scry(card,window,hand,life,lands,library,seed));
                }
            }
            profile="Default";
            for(int seed:SEEDS)
            for(int card=0;card<DIG.length;card++)
            for(int window=1;window<=2;window++)
            for(int lands:card==1||card==2?new int[]{3,4,5,7}:new int[]{4})
            for(int library:new int[]{0,1,2,3,5,20})
                out.printf("D %d %d %d %d %d %s%n",seed,card,window,lands,library,dig(card,window,lands,library,seed));
            // DigForCreature: the card Vivien exiles from the top three.
            {
                var game=game();
                var p=game.getPlayers().get(0);
                game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,6);
                var vivien=script(p,DIG[3]);
                p.getZone(ZoneType.Battlefield).setCards(List.of(vivien));
                var sa=ability(vivien,ApiType.Dig);
                sa.setActivatingPlayer(p);
                for(String group:List.of("c","L","cC","Cc","fc","cf","fC","Li","iL","ai","ia","ea","ae","Le","iLa","aLi",
                        "eai","Lic","iCL","LLL","Lia","fLe","ccL","aae","eLL","iiL","Lfi","CcC")){
                    var cards=new ArrayList<Card>();
                    for(char k:group.toCharArray())cards.add(dug(p,k));
                    p.getZone(ZoneType.Library).setCards(cards);
                    MyRandom.setRandom(new Random(7));
                    Card chosen=SpellApiToAi.Converter.get(sa).chooseSingleEntity(p,sa,cards,false,p,Map.of());
                    out.printf("C %s %d%n",group,cards.indexOf(chosen));
                }
            }
            // Oath of Druids: creatures in library and in play.
            for(int creatures=0;creatures<=4;creatures++)for(int units=0;units<=2;units++){
                var game=game();
                var p=game.getPlayers().get(0);
                var oath=script(p,"oath_of_druids");
                var field=new ArrayList<Card>(List.of(oath));
                for(int i=0;i<units;i++)field.add(TrickReference.creature(p,2,""));
                p.getZone(ZoneType.Battlefield).setCards(field);
                var library=new ArrayList<Card>();
                for(int i=0;i<10;i++)library.add(i<creatures?TrickReference.creature(p,3,""):LandReference.land(p,4));
                p.getZone(ZoneType.Library).setCards(library);
                var dig=oath.getTriggers().get(0).ensureAbility();
                while(dig.getApi()!=ApiType.DigUntil)dig=dig.getSubAbility();
                dig.setActivatingPlayer(p);
                out.printf("O %d %d %b%n",creatures,units,SpellApiToAi.Converter.get(dig).confirmAction(p,dig,null,"",Map.of()));
            }
            // Hermit Druid (DontMillSelf) and Mind Funeral.
            // DigUntilAi draws no random number here.
            for(int seed:new int[]{0})
            for(int library:new int[]{0,5,19,20,30})
            for(int land=0;land<2;land++)
            for(int window=0;window<WINDOWS.length;window++){
                var game=game();
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                game.getPhaseHandler().devModeSet(WINDOWS[window],window<3?p:q,false,6);
                var druid=script(p,"hermit_druid");
                druid.setSickness(false);
                var field=new ArrayList<Card>(lands(p,4,2));
                field.add(druid);
                p.getZone(ZoneType.Battlefield).setCards(field);
                var funeral=script(p,"mind_funeral");
                var held=new ArrayList<Card>(List.of(funeral));
                if(land==1)held.add(LandReference.land(p,4));
                p.getZone(ZoneType.Hand).setCards(held);
                var deck=new ArrayList<Card>();
                for(int i=0;i<library;i++)deck.add(i%2==0?LandReference.land(p,4):TrickReference.creature(p,2,""));
                p.getZone(ZoneType.Library).setCards(deck);
                var theirs=new ArrayList<Card>();
                for(int i=0;i<library;i++)theirs.add(i%2==0?LandReference.land(q,4):TrickReference.creature(q,2,""));
                q.getZone(ZoneType.Library).setCards(theirs);
                var dig=ability(druid,ApiType.DigUntil);
                dig.setActivatingPlayer(p);
                MyRandom.setRandom(new Random(seed));
                boolean activate=SpellApiToAi.Converter.get(dig).canPlayWithSubs(p,dig).willingToPlay();
                int next=MyRandom.getRandom().nextInt(100);
                String cast="-";
                if(window==1||window==2){
                    var mill=ability(funeral,ApiType.DigUntil);
                    mill.setActivatingPlayer(p);
                    MyRandom.setRandom(new Random(seed));
                    boolean play=SpellApiToAi.Converter.get(mill).canPlayWithSubs(p,mill).willingToPlay();
                    var who=mill.getTargets().getFirstTargetedPlayer();
                    cast=(play?1:0)+" "+(play&&who==q?"foe":"-")+" "+MyRandom.getRandom().nextInt(100);
                }
                out.printf("U %d %d %d %d %d %d %s%n",seed,library,land,window,activate?1:0,next,cast);
            }
        }
    }
}
