// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.ability.ApiType;
import forge.game.card.Card;
import forge.game.card.CounterEnumType;
import forge.game.combat.Combat;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.spellability.SpellAbility;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

// CountersPutAllAi, the ChargeToBestCMC and ChargeToBestOppControlledCMC
// logics of CountersPutAi, and EndureAi.
//
// A rows: Gavony Township (AtEOTOrBlock), Black Sun's Zenith (an X -1/-1
// curse, with three or five Swamps), Ajani Goldmane's -1, Ajani
// Steadfast's -2 (OwnCreatsAndOtherPWs, with and without another
// planeswalker of ours) and Leyline of Abundance (AtOppEOT). Our
// creatures and the opponent's (none to three) meet in five windows: our
// first main phase, the opponent's declare blockers step, our second main
// phase, our end step and the opponent's end step. Sorcery-speed abilities
// are only offered in our main phases. Each row records the play decision
// and the X paid.
// T rows: an optional trigger putting a +1/+1 counter on each creature we
// control (doTrigger) on the same boards.
// V rows: Aether Vial's optional upkeep trigger with zero to four charge
// counters and creature cards of various mana values in our library.
// R rows: Ratchet Bomb's charge activation with zero to three counters
// against opposing nonland permanents of various mana values.
// E rows: confirmAction of endure for four hosts in five situations
// against five opposing boards.
// K rows: Krumar Initiate's endure X with a life payment, by window, life
// and number of Swamps.
public class CountersAllReference extends ControlReference {
    static final String[] OURS={"-","1","12","123"};
    static final String[] THEIRS={"-","1","12","123"};
    static final String[] PROFILES={"Default","Cautious","Experimental","Reckless"};

    static Card synth(Player owner,String name,String cost,String types,String pt,String... extra){
        var lines=new ArrayList<>(List.of("Name:"+name,"ManaCost:"+cost,"Types:"+types,"Oracle:Test."));
        if(pt!=null)lines.add("PT:"+pt);
        lines.addAll(List.of(extra));
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TDM",CardRarity.Common),owner);
    }

    static Card script(Player owner,String file){
        try{
            var lines=java.nio.file.Files.readAllLines(java.nio.file.Path.of(ManaOrderReference.res,"cardsfolder",file.substring(0,1),file+".txt"));
            return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TDM",CardRarity.Common),owner);
        }catch(Exception e){throw new RuntimeException(e);}
    }

    static List<Card> army(Player owner,String group){
        var list=new ArrayList<Card>();
        for(char k:group.toCharArray()){
            if(k=='-')continue;
            var c=TrickReference.creature(owner,k-'0',"");
            c.setSickness(false);
            list.add(c);
        }
        return list;
    }

    static Game game(String name){
        var entries=List.of(registered("A"),registered("B"));
        var rules=new GameRules(GameType.Constructed);
        var game=new Game(entries,rules,new Match(rules,entries,name));
        game.setAge(GameStage.Play);
        return game;
    }

    static void window(Game game,int w){
        var p=game.getPlayers().get(0);
        var q=game.getPlayers().get(1);
        var phase=switch(w){
            case 0 -> PhaseType.MAIN1;
            case 1 -> PhaseType.COMBAT_DECLARE_BLOCKERS;
            case 2 -> PhaseType.MAIN2;
            default -> PhaseType.END_OF_TURN;
        };
        game.getPhaseHandler().devModeSet(phase,w==1||w==4?q:p,false,7);
    }

    static SpellAbility ability(Card card,ApiType api){
        for(var sa:card.getSpellAbilities()){
            if(sa.getApi()==api)return sa;
        }
        throw new AssertionError(card.getName()+" "+api);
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
        // EndureAi evaluates the w_x_x_spirit token of the host's edition.
        var tokens=java.nio.file.Files.createTempDirectory("forge-tokens");
        tokens.toFile().deleteOnExit();
        var script="w_x_x_spirit.txt";
        java.nio.file.Files.copy(java.nio.file.Path.of(args[0],"tokenscripts",script),tokens.resolve(script));
        tokens.resolve(script).toFile().deleteOnExit();
        var edition=java.nio.file.Files.createTempDirectory("forge-edition");
        edition.toFile().deleteOnExit();
        var set="Tarkir Dragonstorm.txt";
        java.nio.file.Files.copy(java.nio.file.Path.of(args[0],"editions",set),edition.resolve(set));
        edition.resolve(set).toFile().deleteOnExit();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),new forge.CardStorageReader(tokens.toString(),null,false),null,null,edition.toString(),path,path,path,"LATEST_ART_ALL_EDITIONS",false,true,false,false);
        ManaOrderReference.res=args[0];
        try(var out=new PrintWriter(args[1])){
            for(String mode:PROFILES){
                profile=mode;
                for(int card=0;card<5;card++)
                for(int extra:card==1?new int[]{3,5}:card==3?new int[]{0,1}:new int[]{0})
                for(int ours=0;ours<OURS.length;ours++)
                for(int theirs=0;theirs<THEIRS.length;theirs++)
                for(int w=0;w<5;w++){
                    boolean sorcery=card>=1&&card<=3;
                    if(sorcery&&w!=0&&w!=2)continue;
                    for(int seed=0;seed<4;seed++){
                        var game=game("CountersAll");
                        var p=game.getPlayers().get(0);
                        var q=game.getPlayers().get(1);
                        window(game,w);
                        var mine=army(p,OURS[ours]);
                        var them=army(q,THEIRS[theirs]);
                        Card host;
                        SpellAbility sa;
                        switch(card){
                            case 0 -> {
                                host=ManaOrderReference.card(p,"gavony_township");
                                for(int i:new int[]{0,0,4,4})mine.add(LandReference.land(p,i));
                                mine.add(host);
                                sa=ability(host,ApiType.PutCounterAll);
                            }
                            case 1 -> {
                                host=ManaOrderReference.card(p,"black_suns_zenith");
                                for(int i=0;i<extra;i++)mine.add(LandReference.land(p,2));
                                p.getZone(ZoneType.Hand).setCards(List.of(host));
                                sa=host.getFirstSpellAbility();
                            }
                            case 2,3 -> {
                                host=ManaOrderReference.card(p,card==2?"ajani_goldmane":"ajani_steadfast");
                                host.setCounters(CounterEnumType.LOYALTY,4);
                                mine.add(host);
                                if(extra==1){
                                    var walker=synth(p,"ProbeW","3","Planeswalker",null,"Loyalty:5");
                                    walker.setCounters(CounterEnumType.LOYALTY,5);
                                    mine.add(walker);
                                }
                                sa=ability(host,ApiType.PutCounterAll);
                            }
                            default -> {
                                host=ManaOrderReference.card(p,"leyline_of_abundance");
                                for(int i=0;i<8;i++)mine.add(LandReference.land(p,4));
                                mine.add(host);
                                sa=ability(host,ApiType.PutCounterAll);
                            }
                        }
                        p.getZone(ZoneType.Battlefield).setCards(mine);
                        q.getZone(ZoneType.Battlefield).setCards(them);
                        sa.setActivatingPlayer(p);
                        MyRandom.setRandom(new Random(seed));
                        var decision=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                        Integer x=sa.getXManaCostPaid();
                        out.printf("A %s %d %d %d %d %d %d %d %d%n",mode,card,extra,ours,theirs,w,seed,
                            decision.willingToPlay()?1:0,x==null?-1:x);
                    }
                }
                // An optional trigger on the same boards.
                for(int ours=0;ours<OURS.length;ours++)
                for(int theirs=0;theirs<THEIRS.length;theirs++)
                for(int w=0;w<5;w++){
                    var game=game("CountersAll");
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    window(game,w);
                    var host=synth(p,"Probe Trigger","2","Enchantment",null,
                        "T:Mode$ Phase | Phase$ Upkeep | ValidPlayer$ You | TriggerZones$ Battlefield | OptionalDecider$ You | Execute$ TrigPutCounterAll | TriggerDescription$ Probe.",
                        "SVar:TrigPutCounterAll:DB$ PutCounterAll | ValidCards$ Creature.YouCtrl | CounterType$ P1P1 | CounterNum$ 1");
                    var mine=army(p,OURS[ours]);
                    mine.add(host);
                    p.getZone(ZoneType.Battlefield).setCards(mine);
                    q.getZone(ZoneType.Battlefield).setCards(army(q,THEIRS[theirs]));
                    var sa=host.getTriggers().get(0).ensureAbility();
                    sa.setActivatingPlayer(p);
                    MyRandom.setRandom(new Random(7));
                    boolean trigger=SpellApiToAi.Converter.get(sa).doTrigger(p,sa,false);
                    out.printf("T %s %d %d %d %d%n",mode,ours,theirs,w,trigger?1:0);
                }
                // Aether Vial: creature cards in our library by mana value.
                for(String library:List.of("-","1","12","2233","1144","3","4441","222"))
                for(int counters=0;counters<=4;counters++){
                    var game=game("CountersAll");
                    var p=game.getPlayers().get(0);
                    window(game,0);
                    var vial=ManaOrderReference.card(p,"aether_vial");
                    vial.setCounters(CounterEnumType.CHARGE,counters);
                    p.getZone(ZoneType.Battlefield).setCards(List.of(vial));
                    var cards=new ArrayList<Card>();
                    for(char k:library.toCharArray()){
                        if(k=='-')continue;
                        cards.add(synth(p,"Probe"+k,String.valueOf(k-'0'),"Creature",(k-'0')+"/"+(k-'0')));
                    }
                    // A noncreature card of high mana value is ignored.
                    cards.add(synth(p,"Relic","6","Artifact",null));
                    p.getZone(ZoneType.Library).setCards(cards);
                    var sa=vial.getTriggers().get(0).ensureAbility();
                    sa.setActivatingPlayer(p);
                    MyRandom.setRandom(new Random(7));
                    boolean trigger=SpellApiToAi.Converter.get(sa).doTrigger(p,sa,false);
                    out.printf("V %s %s %d %d%n",mode,library,counters,trigger?1:0);
                }
                // Ratchet Bomb: opposing nonland permanents by mana value.
                for(String board:List.of("-","0","1","12","2233","3","L","LL1","0033"))
                for(int counters=0;counters<=3;counters++){
                    var game=game("CountersAll");
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    window(game,2);
                    var bomb=ManaOrderReference.card(p,"ratchet_bomb");
                    bomb.setCounters(CounterEnumType.CHARGE,counters);
                    p.getZone(ZoneType.Battlefield).setCards(List.of(bomb));
                    var cards=new ArrayList<Card>();
                    for(char k:board.toCharArray()){
                        if(k=='-')continue;
                        cards.add(k=='L'?LandReference.land(q,4):synth(q,"Relic"+k,String.valueOf(k-'0'),"Artifact",null));
                    }
                    q.getZone(ZoneType.Battlefield).setCards(cards);
                    var sa=ability(bomb,ApiType.PutCounter);
                    sa.setActivatingPlayer(p);
                    MyRandom.setRandom(new Random(7));
                    var decision=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                    out.printf("R %s %s %d %d%n",mode,board,counters,decision.willingToPlay()?1:0);
                }
                // Endure: confirmAction decides between counters and a Spirit.
                // Hosts: Fortress Kin-Guard (1/2, endures 1 on entry), a 0/1
                // defender enduring 3, a 2/2 with haste enduring 2 and a 2/2
                // enduring 2 as it attacks.
                // Situations: 0 just entered in our first main phase, 1 the
                // same host without summoning sickness, 2 our second main
                // phase, 3 attacking the opponent (declare attackers),
                // 4 the opponent's turn.
                for(int h=0;h<4;h++)
                for(int s=0;s<5;s++)
                for(String board:List.of("-","1","3","33","5")){
                    var game=game("CountersAll");
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    var ph=game.getPhaseHandler();
                    var phase=switch(s){
                        case 0,1 -> PhaseType.MAIN1;
                        case 2 -> PhaseType.MAIN2;
                        case 3 -> PhaseType.COMBAT_DECLARE_ATTACKERS;
                        default -> PhaseType.MAIN1;
                    };
                    ph.devModeSet(phase,s==4?q:p,false,7);
                    Card host=switch(h){
                        case 0 -> script(p,"fortress_kin_guard");
                        case 1 -> synth(p,"Probe Wall","1","Creature Wall","0/1","K:Defender",
                            "T:Mode$ ChangesZone | ValidCard$ Card.Self | Origin$ Any | Destination$ Battlefield | Execute$ TrigEndure | TriggerDescription$ Probe.",
                            "SVar:TrigEndure:DB$ Endure | Num$ 3");
                        case 2 -> synth(p,"Probe Raider","2","Creature","2/2","K:Haste",
                            "T:Mode$ ChangesZone | ValidCard$ Card.Self | Origin$ Any | Destination$ Battlefield | Execute$ TrigEndure | TriggerDescription$ Probe.",
                            "SVar:TrigEndure:DB$ Endure | Num$ 2");
                        default -> synth(p,"Probe Striker","2","Creature","2/2",
                            "T:Mode$ Attacks | ValidCard$ Card.Self | Execute$ TrigEndure | TriggerDescription$ Probe.",
                            "SVar:TrigEndure:DB$ Endure | Num$ 2");
                    };
                    host.setSickness(s==0);
                    p.getZone(ZoneType.Battlefield).setCards(List.of(host));
                    q.getZone(ZoneType.Battlefield).setCards(army(q,board));
                    if(s==3){
                        var combat=new Combat(p);
                        ph.setCombat(combat);
                        combat.addAttacker(host,q);
                        host.setTapped(true);
                    }
                    var sa=host.getTriggers().get(0).ensureAbility();
                    sa.setActivatingPlayer(p);
                    MyRandom.setRandom(new Random(7));
                    boolean counters=SpellApiToAi.Converter.get(sa).confirmAction(p,sa,null,"",null);
                    out.printf("E %s %d %d %s %d%n",mode,h,s,board,counters?1:0);
                }
                // Krumar Initiate: {X}{B}, {T}, Pay X life: it endures X.
                for(int w:new int[]{0,2})
                for(int swamps:new int[]{1,3,6})
                for(int life:new int[]{3,5,8,20}){
                    var game=game("CountersAll");
                    var p=game.getPlayers().get(0);
                    window(game,w);
                    p.setLife(life,null);
                    var host=script(p,"krumar_initiate");
                    host.setSickness(false);
                    var mine=new ArrayList<Card>(List.of(host));
                    for(int i=0;i<swamps;i++)mine.add(LandReference.land(p,2));
                    p.getZone(ZoneType.Battlefield).setCards(mine);
                    var sa=ability(host,ApiType.Endure);
                    sa.setActivatingPlayer(p);
                    MyRandom.setRandom(new Random(7));
                    var decision=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                    Integer x=sa.getXManaCostPaid();
                    out.printf("K %s %d %d %d %d %d%n",mode,w,swamps,life,decision.willingToPlay()?1:0,
                        decision.willingToPlay()&&x!=null?x:-1);
                }
            }
        }
    }
}
