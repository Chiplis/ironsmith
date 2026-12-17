// SPDX-License-Identifier: GPL-3.0-or-later
// AiController.checkCurseEffects, canPlaySpellOrLandBasic (damage for
// playing, damage from entering, NonStackingEffect) and
// ComputerUtilCard.checkNeedsToPlayReqs, through chooseSpellAbilityToPlay.
// The punishing permanents are the Forge scripts of the named cards.
// Lethal Vapors omits its {0} ability, as noted below.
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

public class PunisherReference extends Reference {
    static String res;

    static Card script(Player owner,String file){
        try{
            var lines=new ArrayList<>(Files.readAllLines(Paths.get(res,"cardsfolder",file)));
            // Lethal Vapors keeps only its entry trigger: the comparison
            // offers the cast and a pass, not the opponent's {0} ability.
            lines.removeIf(line->file.contains("lethal_vapors")&&(line.startsWith("A:")||line.startsWith("SVar:DBSkipTurn")));
            return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),owner);
        }catch(java.io.IOException e){
            throw new RuntimeException(e);
        }
    }

    static Card probe(Player owner,String name,String cost,String types,String pt,String... extra){
        var lines=new ArrayList<>(List.of("Name:"+name,"ManaCost:"+cost,"Types:"+types,"Oracle:Test."));
        if(!pt.isEmpty())lines.add("PT:"+pt);
        lines.addAll(List.of(extra));
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),owner);
    }

    static Card hand(Player p,int k){
        return switch(k){
            case 0->probe(p,"Probe One","1","Creature","1/1");
            case 1->probe(p,"Probe Two","2","Creature","2/2");
            case 2->probe(p,"Probe Flash","2","Creature","2/2","K:Flash");
            case 3->probe(p,"Probe Rock","2","Artifact","");
            case 4->probe(p,"Probe Charm","2","Enchantment","");
            case 5->LandReference.land(p,0);
            case 6->script(p,"p/platinum_angel.txt");
            case 7->script(p,"l/leyline_of_sanctity.txt");
            case 8->script(p,"g/glorious_anthem.txt");
            case 9->script(p,"u/utility_knife.txt");
            case 10->script(p,"h/holy_strength.txt");
            default->script(p,"c/chalice_of_the_void.txt");
        };
    }

    public static void main(String[] args)throws Exception{
        res=args[0];
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        CardType.Constant.ARTIFACT_TYPES.add("Equipment");
        CardType.Constant.CREATURE_TYPES.addAll(List.of("Angel","Ogre","Warrior"));
        for(String type:LandReference.names)CardType.Constant.BASIC_TYPES.add(type);
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        try(var out=new PrintWriter(args[1])){
            for(String mode:List.of("Default","Cautious","Reckless","Experimental"))
            for(int seed=0;seed<4;seed++)
            for(int card=0;card<12;card++)for(int board=0;board<16;board++)
            for(int life:new int[]{2,6,20})for(int phase=0;phase<3;phase++){
                profile=mode;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Punisher"));
                game.setAge(GameStage.Play);
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                var ai=((PlayerControllerAi)p.getController()).getAi();
                p.setLife(life,null);
                game.getPhaseHandler().devModeSet(phase==0?PhaseType.MAIN1:phase==1?PhaseType.MAIN2:PhaseType.END_OF_TURN,phase==2?q:p,false,5);
                var mine=new ArrayList<Card>();
                for(int i=0;i<8;i++)mine.add(LandReference.land(p,0));
                var theirs=new ArrayList<Card>();
                var grave=new ArrayList<Card>();
                switch(board){
                    case 1,2->{
                        var c=script(q,"c/chalice_of_the_void.txt");
                        c.setCounters(CounterEnumType.CHARGE,board);
                        theirs.add(c);
                    }
                    case 3->theirs.add(script(q,"r/ruric_thar_the_unbowed.txt"));
                    case 4->theirs.add(script(q,"a/ankh_of_mishra.txt"));
                    case 5->theirs.add(script(q,"p/painful_quandary.txt"));
                    case 6->theirs.add(script(q,"l/lethal_vapors.txt"));
                    case 7->theirs.add(script(q,"p/presence_of_the_master.txt"));
                    case 8->theirs.add(script(q,"p/price_of_glory.txt"));
                    case 9->{
                        theirs.add(script(q,"b/bazaar_of_wonders.txt"));
                        theirs.add(hand(q,1));
                    }
                    case 10->{
                        theirs.add(script(q,"b/bazaar_of_wonders.txt"));
                        grave.add(hand(q,1));
                    }
                    case 11->mine.add(script(p,"p/platinum_angel.txt"));
                    case 12->mine.add(script(p,"l/leyline_of_sanctity.txt"));
                    case 13->mine.add(script(p,"g/glorious_anthem.txt"));
                    case 14->mine.add(hand(p,0));
                    case 15->{for(int i=0;i<4;i++)theirs.add(hand(q,0));}
                    default->{}
                }
                for(var c:mine)c.setSickness(false);
                for(var c:theirs)c.setSickness(false);
                p.getZone(ZoneType.Battlefield).setCards(mine);
                q.getZone(ZoneType.Battlefield).setCards(theirs);
                q.getZone(ZoneType.Graveyard).setCards(grave);
                var held=hand(p,card);
                p.getZone(ZoneType.Hand).setCards(List.of(held));
                MyRandom.setRandom(new Random(seed));
                var choice=ai.chooseSpellAbilityToPlay();
                String result="-";
                if(choice!=null&&!choice.isEmpty()){
                    var sa=choice.get(0);
                    var host=sa.getHostCard();
                    if(host==held){
                        result=held.getManaCost().countX()>0?"X"+sa.getXManaCostPaid():"C";
                    }else{
                        result="A"+theirs.indexOf(host)+mine.indexOf(host);
                    }
                }
                out.printf("%s %d %d %d %d %d %s%n",mode,seed,card,board,life,phase,result);
            }
        }
    }
}
