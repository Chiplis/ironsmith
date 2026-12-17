// SPDX-License-Identifier: GPL-3.0-or-later
// ChooseGenericAi.chooseSingleSpellAbility and checkAiLogic on the
// GenericChoice abilities of real card scripts read from the pinned
// checkout. Rows: kind, the varied inputs, the chosen index (-1 for
// none), and the next MyRandom draw to compare random consumption.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.ability.AbilityFactory;
import forge.game.card.Card;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.spellability.SpellAbility;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.nio.file.*;
import java.util.*;

public class GenericChoiceReference extends ControlReference {
    static String res;

    static Card load(Player owner,String file){
        try{
            var lines=Files.readAllLines(Path.of(res,"cardsfolder",file));
            return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Rare),owner);
        }catch(java.io.IOException e){throw new RuntimeException(e);}
    }

    static SpellAbility choice(Card host,String svar){
        var sa=AbilityFactory.getAbility(host.getSVar(svar),host);
        sa.setActivatingPlayer(host.getOwner());
        return sa;
    }

    static int choose(Player player,SpellAbility sa,int seed){
        var spells=new ArrayList<SpellAbility>(sa.getAdditionalAbilityList("Choices"));
        for(var sp:spells)sp.setActivatingPlayer(sa.getActivatingPlayer());
        MyRandom.setRandom(new Random(seed));
        var chosen=new forge.ai.ability.ChooseGenericAi().chooseSingleSpellAbility(player,sa,spells,Map.of());
        return spells.indexOf(chosen);
    }

    static void hand(Player p,int n){
        var cards=new ArrayList<Card>();
        for(int i=0;i<n;i++)cards.add(CurveReference.card(p,1+i%5));
        p.getZone(ZoneType.Hand).setCards(cards);
    }

    public static void main(String[] args)throws Exception{
        res=args[0];
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        CardType.Constant.BASIC_TYPES.add("Forest");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var SEEDS=new int[]{0,1,2,3,4000,5000,31337,123456};
        var WINDOWS=List.of(PhaseType.MAIN1,PhaseType.UPKEEP,PhaseType.END_OF_TURN);
        var empty=Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        var sieges=List.of("c/citadel_siege.txt","f/frontier_siege.txt","o/outpost_siege.txt","m/monastery_siege.txt",
            "p/palace_siege.txt","s/struggle_for_project_purity.txt","m/mirrodin_besieged.txt","b/battle_of_hoover_dam.txt");
        try(var out=new PrintWriter(args[1])){
            for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"GenericChoice"));
                game.setAge(GameStage.Play);
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,6);
                // Khans, Dragons and the unhandled siege logics (first choice).
                for(int k=0;k<sieges.size();k++){
                    var host=load(p,sieges.get(k));
                    var sa=choice(host,"SiegeChoice");
                    boolean play=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
                    for(int seed:SEEDS){
                        int index=choose(p,sa,seed);
                        out.printf("K %d %s %d %d %d %d%n",k,mode,seed,play?1:0,index,MyRandom.getRandom().nextInt(100));
                    }
                }
                // BestOption: Season of Gathering's artifact or enchantment sweep.
                // The choices are subabilities whose restrictions require the
                // battlefield, so a resolving sorcery never finds a willing one.
                var season=load(p,"s/season_of_gathering.txt");
                game.getStackZone().add(season);
                var best=choice(season,"DBChoose");
                for(String mine:List.of("-","A","B","E","AB","1E","AEE","3"))
                for(String theirs:List.of("-","A","B","E","BB","AE","2B","EEB","AAE"))
                for(int window=0;window<WINDOWS.size();window++){
                    field(p,mine);
                    field(q,theirs);
                    game.getPhaseHandler().devModeSet(WINDOWS.get(window),window==0?p:q,false,6);
                    MyRandom.setRandom(new Random(3));
                    boolean play=SpellApiToAi.Converter.get(best).canPlayWithSubs(p,best).willingToPlay();
                    int index=choose(p,best,3);
                    out.printf("B %s %s %s %d %d %d %d%n",mine,theirs,mode,window,play?1:0,index,MyRandom.getRandom().nextInt(100));
                }
                game.getStackZone().remove(season);
                field(p,"-");
                field(q,"-");
                game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,6);
                // SoulEcho: the opponent of the controller chooses.
                var echo=load(p,"s/soul_echo.txt");
                var trigger=choice(echo,"TrigChoose");
                for(int life:new int[]{1,5,9,10,11,20})
                for(int seed:SEEDS){
                    p.setLife(life,null);
                    int index=choose(q,trigger,seed);
                    out.printf("E %d %s %d %d %d%n",life,mode,seed,index,MyRandom.getRandom().nextInt(100));
                }
                p.setLife(20,null);
                // Random: Liar's Pendulum's guess and Decoy Gambit's choice.
                var random=List.of(choice(load(p,"l/liars_pendulum.txt"),"DBGuess"),choice(load(p,"d/decoy_gambit.txt"),"DBChoice"));
                for(int k=0;k<random.size();k++)
                for(int creatures=0;creatures<4;creatures++)
                for(int cards=1;cards<=6;cards++)
                for(int window=0;window<WINDOWS.size();window++)
                for(int seed:SEEDS){
                    field(q,"123".substring(0,creatures));
                    hand(q,cards);
                    game.getPhaseHandler().devModeSet(WINDOWS.get(window),window==0?p:q,false,6);
                    int index=choose(q,random.get(k),seed);
                    out.printf("R %d %d %d %d %s %d %d %d%n",k,creatures,cards,window,mode,seed,index,MyRandom.getRandom().nextInt(100));
                }
                field(q,"-");
                q.getZone(ZoneType.Hand).setCards(List.of());
                // SelfOthers: Feed the Machine's target opponent chooses.
                var feed=choice(load(p,"f/feed_the_machine.txt"),"DBChoose");
                for(int creatures=0;creatures<4;creatures++)
                for(int seed:SEEDS){
                    field(q,"123".substring(0,creatures));
                    int index=choose(q,feed,seed);
                    out.printf("O %d %s %d %d %d%n",creatures,mode,seed,index,MyRandom.getRandom().nextInt(100));
                }
                field(q,"-");
            }
        }
    }
}
