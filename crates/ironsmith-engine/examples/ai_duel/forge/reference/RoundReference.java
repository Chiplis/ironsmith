// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.card.CardCollection;
import forge.game.ability.AbilityFactory;
import forge.game.combat.Combat;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class RoundReference extends Reference {
    static Card makeCard(Player owner,char key){
        if(key<'8')return TempoReference.card(owner,key-'0');
        var lines=new ArrayList<String>();
        if(key>='M'){
            lines.addAll(SeasonReference.creature(key));
        }else if(key>='A'&&key<='D'){
            int n=key=='C'?1:key=='D'?4:2;
            String ability=List.of("Flying","Reach","Deathtouch","Trample").get(key-'A');
            lines.addAll(List.of("Name:Threat"+key,"ManaCost:"+n,"Types:Creature","PT:"+n+"/"+n,"K:"+ability,"Oracle:"+ability));
        }else{
            int cost="9EGJL".indexOf(key)>=0?2:1;
            String effect=switch(key){
                case '8'->"DealDamage | ValidTgts$ Creature,Player | NumDmg$ 2";
                case '9'->"Destroy | ValidTgts$ Creature";
                case 'E'->"Draw | Defined$ You | NumCards$ 2";
                case 'F'->"Pump | ValidTgts$ Creature | NumAtt$ +3 | NumDef$ +3";
                case 'G'->"Counter | TargetType$ Spell | ValidTgts$ Card";
                case 'H'->"ChangeZone | Origin$ Battlefield | Destination$ Hand | ValidTgts$ Creature";
                case 'I'->"GainLife | LifeAmount$ 3 | Defined$ You";
                case 'J'->"Dig | DigNum$ 3 | ChangeNum$ 1 | NoReveal$ True";
                case 'K'->"Scry | ScryNum$ 2";
                case 'L'->"ChangeZone | Origin$ Battlefield | Destination$ Exile | ValidTgts$ Creature";
                default->throw new AssertionError(key);
            };
            lines.addAll(List.of("Name:Action"+key,"ManaCost:"+cost,"Types:Instant",
                "A:SP$ "+effect+" | Cost$ "+cost+" | SpellDescription$ Probe.","Oracle:Probe."));
        }
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),owner);
    }
    static String state(Player p) {
        // IronSmith removes the losing player's cards during elimination.
        // Compare life after lethal damage and all zones until that point.
        if(p.getLife()<=0)return p.getLife()+"///";
        var result=new StringBuilder().append(p.getLife());
        for(var zone:List.of(ZoneType.Hand,ZoneType.Battlefield,ZoneType.Graveyard)){
            var list=new ArrayList<String>();
            for(var c:p.getCardsIn(zone)){
                list.add((c.isLand()?"0":c.getName().substring(6))+(zone==ZoneType.Battlefield && c.isTapped()?"t":""));
            }
            Collections.sort(list);
            result.append("/").append(String.join("",list));
        }
        return result.toString();
    }
    public static void main(String[] args)throws Exception{
        play(args,List.of(
                    new String[]{"001022300104025004501001000","0000000000000000000000000000"},
                    new String[]{"001022300104025004501001000","0020134050041200521015031100"},
                    new String[]{"001067300104025004501001000","0020134050061200521015031100"},
                    new String[]{"001267400103025004501001000","0010174050031200521015031100"}
                ));
    }

    static void play(String[] args,List<String[]> pairings)throws Exception{
        play(args,pairings,false);
    }

    static void play(String[] args,List<String[]> pairings,boolean differentProfiles)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        CardType.Constant.BASIC_TYPES.add("Forest");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        try(var out=new PrintWriter(args[1])){
            for(int seed:List.of(7,0,42,99))for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                for(String[] decks:pairings){
                var first=registered("A");
                if(differentProfiles)profile=switch(mode){
                    case "Cautious"->"Reckless";
                    case "Reckless"->"Experimental";
                    case "Experimental"->"Default";
                    default->"Cautious";
                };
                out.printf("Game %s %s %s %d%s%n",mode,decks[0],decks[1],seed,differentProfiles?" "+profile:"");
                var entries=List.of(first,registered("B"));
                profile=mode;
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Match"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                int k=0;
                for(var owner:game.getPlayers()){
                    var cards=new ArrayList<Card>();
                    for(char c:decks[k++].toCharArray())cards.add(makeCard(owner,c));
                    owner.getZone(ZoneType.Hand).setCards(cards.subList(0,7));
                    owner.getZone(ZoneType.Library).setCards(cards.subList(7,cards.size()));
                }
                // Avoid counting scheduler delays as deliberate passes in
                // multi-turn comparisons on busy build hosts.
                game.AI_TIMEOUT=120;
                game.setAge(GameStage.Play);
                game.setStartingPlayer(p);
                MyRandom.setRandom(new Random(seed));
                var phases=game.getPhaseHandler();
                phases.setupFirstTurn(p,null);
                for(int i=0;i<1500 && phases.getTurn()<=16 && !game.isGameOver();i++){
                    var phase=phases.getPhase();
                    int turn=phases.getTurn();
                    phases.mainLoopStep();
                    if(phase!=phases.getPhase() && phases.getPhase()==PhaseType.COMBAT_DECLARE_BLOCKERS){
                        var combat=phases.getCombat();
                        out.printf("Attack %d",turn);
                        for(var attacker:combat.getAttackers()){
                            out.print(" "+attacker.getNetPower()+"/");
                            for(var blocker:combat.getBlockers(attacker))out.print(blocker.getNetPower());
                        }
                        out.println();
                    }
                    if(phase==phases.getPhase() && !game.isGameOver())continue;
                    int marker=phase==PhaseType.MAIN1?1:phase==PhaseType.COMBAT_END?2:phase==PhaseType.MAIN2?3:0;
                    if(game.isGameOver() && marker==0)marker=2;
                    if(marker!=0){
                        out.printf("%d %d %s %s%n",turn,marker,state(p),state(q));
                        out.flush();
                    }
                }
                if(!game.isGameOver() && phases.getTurn()<=16)throw new AssertionError("stalled");
                out.printf("Final %d %d %d%n",phases.getTurn(),p.getLife(),q.getLife());
                }
            }
        }
    }
}
