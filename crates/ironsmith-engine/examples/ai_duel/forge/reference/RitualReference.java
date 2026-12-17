// SPDX-License-Identifier: GPL-3.0-or-later
// Probe ManaAi: doManaRitualLogic for Dark Ritual, Seething Song, Black
// Mana Battery and Rousing Refrain, and the ActivateOnce end step
// activation of a mana ability under Tyvar the Bellicose.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.card.CounterEnumType;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.nio.file.*;
import java.util.*;

public class RitualReference extends ControlReference {
    static String res;
    static final String[] RITUALS = {"dark_ritual","seething_song","black_mana_battery","rousing_refrain"};
    // Candidates: name, cost, type line, haste.
    static final String[][] CANDIDATES = {
        {"Ogre3","2 B","Creature Ogre",""},
        {"Raider3","2 B","Creature Ogre","K:Haste"},
        {"Raider4","3 B","Creature Ogre","K:Haste"},
        {"Ogre5","4 B","Creature Ogre",""},
        {"Raider5","4 B","Creature Ogre","K:Haste"},
        {"Goblin4","3 R","Creature Goblin","K:Haste"},
        {"Goblin5","4 R","Creature Goblin",""},
        {"Insight","2 B","Instant",""},
        {"Bear4","3 G","Creature Bear","K:Haste"},
        {"Golem4","4","Artifact Creature Golem","K:Haste"},
    };
    // Hands as candidate indexes.
    static final int[][] HANDS = {{0},{1},{2},{3},{4},{5},{6},{7},{8},{9},{2,5},{}};
    // Lands: 2 is Swamp, 3 is Mountain.
    static final int[][] LANDS = {{2},{2,2},{2,2,2},{3},{3,3},{3,3,3},{2,3},{3,2,3},{2,3,2}};

    static Card script(Player owner,String file){
        try{
            var lines=Files.readAllLines(Path.of(res,"cardsfolder",file.substring(0,1),file+".txt"));
            return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),owner);
        }catch(Exception e){throw new RuntimeException(e);}
    }

    static Card candidate(Player owner,int i){
        var c=CANDIDATES[i];
        var lines=new ArrayList<>(List.of("Name:"+c[0],"ManaCost:"+c[1],"Types:"+c[2],"Oracle:Test."));
        if(c[2].contains("Creature"))lines.add("PT:"+c[0].replaceAll("\\D","")+"/"+c[0].replaceAll("\\D",""));
        if(c[2].equals("Instant"))lines.add("A:SP$ Draw | NumCards$ 2 | SpellDescription$ Draw two cards.");
        if(!c[3].isEmpty())lines.add(c[3]);
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),owner);
    }

    static Game game(String name){
        var entries=List.of(registered("A"),registered("B"));
        var rules=new GameRules(GameType.Constructed);
        var game=new Game(entries,rules,new Match(rules,entries,name));
        game.setAge(GameStage.Play);
        return game;
    }

    static PhaseType phase(int window){
        return new PhaseType[]{PhaseType.MAIN1,PhaseType.MAIN2,PhaseType.END_OF_TURN,PhaseType.END_OF_TURN}[window];
    }

    // Windows: 0 our first main, 1 our second main, 2 opponent's end step, 3 our end step.
    static String ritual(int ritual,int hand,int lands,int window,int extra,int seed){
        var game=game("Ritual");
        var p=game.getPlayers().get(0);
        var q=game.getPlayers().get(1);
        game.getPhaseHandler().devModeSet(phase(window),window==2?q:p,false,5);
        var mine=new ArrayList<Card>();
        for(int i:HANDS[hand])mine.add(candidate(p,i));
        var field=new ArrayList<Card>();
        for(int i:LANDS[lands])field.add(LandReference.land(p,i));
        Card host;
        if(ritual==2){
            host=script(p,RITUALS[ritual]);
            host.setCounters(CounterEnumType.CHARGE,extra);
            field.add(host);
        }else{
            host=script(p,RITUALS[ritual]);
            mine.add(host);
        }
        p.getZone(ZoneType.Hand).setCards(mine);
        p.getZone(ZoneType.Battlefield).setCards(field);
        var theirs=new ArrayList<Card>();
        for(int i=0;i<(ritual==3?extra:3);i++)theirs.add(candidate(q,0));
        q.getZone(ZoneType.Hand).setCards(theirs);
        var sa=ritual==2
            ?host.getManaAbilities().stream().filter(a->a.hasParam("AILogic")).findFirst().get()
            :host.getFirstSpellAbility();
        sa.setActivatingPlayer(p);
        sa.resetTargets();
        MyRandom.setRandom(new Random(seed));
        var result=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
        String x="-";
        if(ritual==2&&result.willingToPlay())x=String.valueOf(sa.getXManaCostPaid());
        String target="-";
        if(ritual==3&&result.willingToPlay()){
            var who=sa.getTargets().getFirstTargetedPlayer();
            target=who==q?"foe":who==p?"self":"?";
        }
        return (result.willingToPlay()?"play":"pass")+" "+x+" "+target;
    }

    // ActivateOnce: an untapped mana creature with Tyvar's granted trigger.
    static String once(int tyvar,int source,int sick,int window,int seed){
        var game=game("Once");
        var p=game.getPlayers().get(0);
        var q=game.getPlayers().get(1);
        game.getPhaseHandler().devModeSet(phase(window),window==2?q:p,false,5);
        var field=new ArrayList<Card>();
        var host=source==0?script(p,"llanowar_elves"):LandReference.land(p,4);
        host.setSickness(sick==1);
        field.add(host);
        if(tyvar==1){
            var t=script(p,"tyvar_the_bellicose");
            t.setSickness(false);
            field.add(t);
        }
        p.getZone(ZoneType.Battlefield).setCards(field);
        game.getAction().checkStaticAbilities();
        var sa=host.getManaAbilities().get(0);
        sa.setActivatingPlayer(p);
        MyRandom.setRandom(new Random(seed));
        return SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay()?"play":"pass";
    }

    // Rituals with game-dependent amounts and Mana spells without AILogic.
    static final String[] MORE = {"songs_of_the_damned","cabal_ritual","rite_of_flame","channel_the_suns","manamorphose","irencrag_feat"};
    // Cards in our graveyard: creature cards, except Rite of Flame copies.
    static final int[][] MORE_EXTRAS = {{0,5},{0,7},{0,2},{0},{0},{0}};

    static String more(int ritual,int hand,int lands,int window,int extra){
        var game=game("More");
        var p=game.getPlayers().get(0);
        var q=game.getPlayers().get(1);
        game.getPhaseHandler().devModeSet(phase(window),window==2?q:p,false,5);
        var mine=new ArrayList<Card>();
        for(int i:HANDS[hand])mine.add(candidate(p,i));
        var field=new ArrayList<Card>();
        for(int i:LANDS[lands])field.add(LandReference.land(p,i));
        var host=script(p,MORE[ritual]);
        mine.add(host);
        var yard=new ArrayList<Card>();
        for(int i=0;i<extra;i++)yard.add(ritual==2?script(p,MORE[ritual]):candidate(p,0));
        p.getZone(ZoneType.Hand).setCards(mine);
        p.getZone(ZoneType.Battlefield).setCards(field);
        p.getZone(ZoneType.Graveyard).setCards(yard);
        var theirs=new ArrayList<Card>();
        for(int i=0;i<3;i++)theirs.add(candidate(q,0));
        q.getZone(ZoneType.Hand).setCards(theirs);
        var sa=host.getFirstSpellAbility();
        sa.setActivatingPlayer(p);
        sa.resetTargets();
        MyRandom.setRandom(new Random(0));
        return SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay()?"play":"pass";
    }

    public static void main(String[] args)throws Exception{
        res=args[0];
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        for(String type:LandReference.names) CardType.Constant.BASIC_TYPES.add(type);
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        try(var out=new PrintWriter(args[1])){
            for(String mode:List.of("Default","Cautious","Experimental","Reckless")){
                profile=mode;
                for(int seed=0;seed<4;seed++)
                for(int ritual=0;ritual<RITUALS.length;ritual++){
                    int[] extras=ritual==2?new int[]{0,1,2,4}:ritual==3?new int[]{0,4,7,9}:new int[]{0};
                    for(int extra:extras)for(int hand=0;hand<HANDS.length;hand++)
                    for(int lands=0;lands<LANDS.length;lands++)for(int window=0;window<3;window++)
                        out.printf("R %s %d %d %d %d %d %d %s%n",mode,seed,ritual,extra,hand,lands,window,ritual(ritual,hand,lands,window,extra,seed));
                }
                for(int seed=0;seed<4;seed++)
                for(int tyvar=0;tyvar<2;tyvar++)for(int source=0;source<2;source++)
                for(int sick=0;sick<2;sick++)for(int window=0;window<4;window++)
                    out.printf("O %s %d %d %d %d %d %s%n",mode,seed,tyvar,source,sick,window,once(tyvar,source,sick,window,seed));
            }
            profile="Default";
            for(int ritual=0;ritual<MORE.length;ritual++)for(int extra:MORE_EXTRAS[ritual])
            for(int hand=0;hand<HANDS.length;hand++)for(int lands=0;lands<LANDS.length;lands++)
            for(int window=0;window<3;window++)
                out.printf("N Default 0 %d %d %d %d %d %s%n",ritual,extra,hand,lands,window,more(ritual,hand,lands,window,extra));
        }
    }
}
