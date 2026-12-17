// SPDX-License-Identifier: GPL-3.0-or-later
// DamageDealAi card logics on real card scripts: XLifeDrain (Drain Life,
// Soul Burn), ProcRaid (Firecannon Blast), Triskelion (Walking Ballista,
// Triskelion), Polukranos (the monstrosity activation and its trigger),
// OpponentGainLife (Fiery Justice), the SarkhanTheMad handlers and the
// SelfDamage, OppAtTenLife, PingAfterAttack, NinThePainArtist and WildHunt
// gates. Each row records the decision of canPlayWithSubs (or doTriggerAI
// for the monstrosity trigger), the X paid, the chosen targets with any
// divided amounts and the next random number.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.ability.AbilityKey;
import forge.game.ability.ApiType;
import forge.game.card.Card;
import forge.game.card.CounterEnumType;
import forge.game.combat.Combat;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.spellability.SpellAbility;
import forge.game.trigger.TriggerType;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class DamageLogicReference extends ControlReference {
    static Game game;
    static Player p;
    static Player q;

    static void start(int window){
        var entries=List.of(registered("A"),registered("B"));
        var rules=new GameRules(GameType.Constructed);
        game=new Game(entries,rules,new Match(rules,entries,"DamageLogic"));
        game.setAge(GameStage.Play);
        p=game.getPlayers().get(0);
        q=game.getPlayers().get(1);
        var phase=switch(window){
            case 0->PhaseType.MAIN1;
            case 1->PhaseType.COMBAT_DECLARE_ATTACKERS;
            case 2->PhaseType.MAIN2;
            case 3->PhaseType.END_OF_TURN;
            default->PhaseType.COMBAT_DECLARE_BLOCKERS;
        };
        game.getPhaseHandler().devModeSet(phase,window<3?p:q,false,7);
    }

    // The front face of a card script.
    static Card load(Player owner,String file){
        try{
            var lines=new ArrayList<String>();
            for(var line:java.nio.file.Files.readAllLines(java.nio.file.Path.of(DamageReference.res,"cardsfolder",file.substring(0,1),file+".txt"))){
                if(line.equals("ALTERNATE"))break;
                if(!line.isBlank()&&!line.startsWith("AlternateMode"))lines.add(line);
            }
            return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),owner);
        }catch(java.io.IOException e){
            throw new RuntimeException(e);
        }
    }

    static Card creature(Player owner,String name,String types,int power,int toughness){
        var lines=List.of("Name:"+name,"ManaCost:"+Math.max(1,power),"Types:Creature "+types,"PT:"+power+"/"+toughness,"Oracle:Unit.");
        var c=Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),owner);
        c.setSickness(false);
        return c;
    }

    // Opposing creatures, one n/n Threat per digit.
    static List<Card> threats(String board){
        var theirs=new ArrayList<Card>();
        for(char k:board.toCharArray())if(k!='-'){
            var c=DamageReference.threat(q,k-'0');
            c.setSickness(false);
            theirs.add(c);
        }
        q.getZone(ZoneType.Battlefield).setCards(theirs);
        return theirs;
    }

    static List<Card> lands(Player owner,String colors){
        var list=new ArrayList<Card>();
        for(char k:colors.toCharArray())list.add(LandReference.land(owner,"WUBRG".indexOf(k)));
        return list;
    }

    static SpellAbility ability(Card host,ApiType api){
        var sa=host.getSpellAbilities().stream().filter(a->a.getApi()==api).findFirst().get();
        sa.setActivatingPlayer(p);
        sa.resetTargets();
        return sa;
    }

    static String label(Object e){
        if(e instanceof Player who)return who==q?"P":"Y";
        var c=(Card)e;
        if(c.getName().startsWith("Threat"))return "c"+c.getNetToughness();
        return c.getController()==p?"m":"x";
    }

    static String targets(SpellAbility sa){
        var tokens=new ArrayList<String>();
        for(var t=sa;t!=null;t=t.getSubAbility())for(var e:t.getTargets()){
            String n=label(e);
            if(t.isDividedAsYouChoose()&&t.getDividedValue(e)!=null)n+=":"+t.getDividedValue(e);
            tokens.add(n);
        }
        return tokens.isEmpty()?"-":String.join(",",tokens);
    }

    static void decide(PrintWriter out,SpellAbility sa,int seed){
        MyRandom.setRandom(new Random(seed));
        boolean play=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
        record(out,sa,play);
    }

    static void record(PrintWriter out,SpellAbility sa,boolean play){
        Integer x=sa.getRootAbility().getXManaCostPaid();
        out.printf("%d %d %s %d%n",play?1:0,play&&x!=null?x:0,play?targets(sa):"-",MyRandom.getRandom().nextInt(100));
    }

    public static void main(String[] args)throws Exception{
        DamageReference.res=args[0];
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        for(String t:List.of("Plains","Island","Swamp","Mountain","Forest"))CardType.Constant.BASIC_TYPES.add(t);
        for(String t:List.of("Wolf","Dragon","Hydra","Construct","Human","Shaman","Vedalken","Wizard","Soldier"))CardType.Constant.CREATURE_TYPES.add(t);
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        try(var out=new PrintWriter(args[1])){
            for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                // XLifeDrain: X from the black (or black and red) mana left.
                for(int card=0;card<2;card++)
                for(String mana:List.of("BB","BBBB","BBBBBB","BBRR","BBBBRR"))
                for(String board:List.of("-","1","3","5","13","35"))
                for(int life:new int[]{3,10,20})
                for(int seed=0;seed<4;seed++){
                    start(0);
                    var host=load(p,card==0?"drain_life":"soul_burn");
                    var hand=new ArrayList<Card>(List.of(host));
                    hand.addAll(lands(p,"BBB"));
                    p.getZone(ZoneType.Hand).setCards(hand);
                    p.getZone(ZoneType.Battlefield).setCards(lands(p,mana));
                    threats(board);
                    q.setLife(life,null);
                    var sa=host.getFirstSpellAbility();
                    sa.setActivatingPlayer(p);
                    sa.resetTargets();
                    out.printf("%s X %d %s %s %d %d ",mode,card,mana,board,life,seed);
                    decide(out,sa,seed);
                }
                // ProcRaid.6: hold until we attacked, then 6 damage.
                for(String board:List.of("-","1","3","5","35"))
                for(int ours=0;ours<3;ours++)
                for(int window=0;window<4;window++)
                for(int seed=0;seed<4;seed++){
                    start(window);
                    var host=load(p,"firecannon_blast");
                    var hand=new ArrayList<Card>(List.of(host));
                    hand.addAll(lands(p,"RRR"));
                    p.getZone(ZoneType.Hand).setCards(hand);
                    var field=new ArrayList<Card>(lands(p,"RRRR"));
                    if(ours>0){
                        var ally=creature(p,"Ally","Soldier",3,3);
                        field.add(ally);
                        // ours==2: the ally attacked this turn.
                        if(ours==2&&window!=3&&window!=0){
                            ally.setTapped(true);
                            p.addCreaturesAttackedThisTurn(ally,q);
                            if(window==1){
                                var combat=new Combat(p);
                                game.getPhaseHandler().setCombat(combat);
                                combat.addAttacker(ally,q);
                            }
                        }
                    }
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    threats(board);
                    out.printf("%s R %s %d %d %d ",mode,board,ours,window,seed);
                    decide(out,ability(host,ApiType.DealDamage),seed);
                }
                // Triskelion: spend counters only when dying, to kill or to finish.
                for(int card=0;card<2;card++)
                for(int counters:new int[]{1,2,4})
                for(String board:List.of("-","1","3","13"))
                for(int life:new int[]{3,10,20})
                for(int window=0;window<5;window++)
                for(int attack=0;attack<(window==1?2:1);attack++)
                for(int seed=0;seed<4;seed++){
                    start(window);
                    var host=load(p,card==0?"walking_ballista":"triskelion");
                    host.setSickness(false);
                    host.setCounters(CounterEnumType.P1P1,counters);
                    p.getZone(ZoneType.Hand).setCards(lands(p,"RRR"));
                    p.getZone(ZoneType.Battlefield).setCards(List.of(host));
                    var theirs=threats(board);
                    q.setLife(life,null);
                    if(window==1&&attack==1){
                        host.setTapped(true);
                        p.addCreaturesAttackedThisTurn(host,q);
                        var combat=new Combat(p);
                        game.getPhaseHandler().setCombat(combat);
                        combat.addAttacker(host,q);
                    }
                    if(window==4&&!theirs.isEmpty()){
                        var big=theirs.get(theirs.size()-1);
                        var combat=new Combat(q);
                        game.getPhaseHandler().setCombat(combat);
                        combat.addAttacker(big,p);
                        combat.addBlocker(big,host);
                    }
                    out.printf("%s T %d %d %s %d %d %d %d ",mode,card,counters,board,life,window,attack,seed);
                    decide(out,ability(host,ApiType.DealDamage),seed);
                }
                // Polukranos: the monstrosity activation, then its trigger.
                for(String mana:List.of("GGG","GGGGG","GGGGGGG"))
                for(String board:List.of("-","1","3","13","5","55"))
                for(int window=0;window<4;window++)
                for(int seed=0;seed<4;seed++){
                    start(window);
                    var host=load(p,"polukranos_world_eater");
                    host.setSickness(false);
                    p.getZone(ZoneType.Hand).setCards(lands(p,"GG"));
                    var field=new ArrayList<Card>(lands(p,mana));
                    field.add(host);
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    threats(board);
                    out.printf("%s K %s %s %d %d ",mode,mana,board,window,seed);
                    decide(out,ability(host,ApiType.PutCounter),seed);
                }
                for(int x:new int[]{1,2,3,4,6,9})
                for(String board:List.of("-","1","3","13","5","55","113","2222"))
                for(int seed=0;seed<4;seed++){
                    start(0);
                    var host=load(p,"polukranos_world_eater");
                    host.setSickness(false);
                    host.setCounters(CounterEnumType.P1P1,x);
                    host.setMonstrous(true);
                    p.getZone(ZoneType.Battlefield).setCards(List.of(host));
                    threats(board);
                    var trigger=host.getTriggers().stream().filter(t->t.getMode()==TriggerType.BecomeMonstrous).findFirst().get();
                    var sa=trigger.ensureAbility();
                    sa.setActivatingPlayer(p);
                    sa.setTriggeringObject(AbilityKey.MonstrosityAmount,x);
                    sa.resetTargets();
                    out.printf("%s M %d %s %d ",mode,x,board,seed);
                    MyRandom.setRandom(new Random(seed));
                    boolean play=SpellApiToAi.Converter.get(sa).doTrigger(p,sa,true);
                    record(out,sa,play);
                }
                // OpponentGainLife: Fiery Justice keeps off a lone opponent.
                for(String board:List.of("-","1","3","13","5","113"))
                for(int life:new int[]{3,10,20})
                for(int window=0;window<4;window++)
                for(int seed=0;seed<4;seed++){
                    start(window);
                    var host=load(p,"fiery_justice");
                    var hand=new ArrayList<Card>(List.of(host));
                    hand.addAll(lands(p,"RGW"));
                    p.getZone(ZoneType.Hand).setCards(hand);
                    p.getZone(ZoneType.Battlefield).setCards(lands(p,"RGW"));
                    threats(board);
                    q.setLife(life,null);
                    out.printf("%s J %s %d %d %d ",mode,board,life,window,seed);
                    decide(out,ability(host,ApiType.DealDamage),seed);
                }
                // SarkhanTheMad through the Dig, SacrificeAll and EachDamage handlers.
                for(int loyalty:new int[]{1,2,4,7})
                for(String mine:List.of("-","2","6","D","2D","DD"))
                for(int life:new int[]{3,10,20})
                for(int window:new int[]{0,2})
                for(int which=0;which<3;which++)
                for(int seed=0;seed<4;seed++){
                    start(window);
                    var host=load(p,"sarkhan_the_mad");
                    host.setCounters(CounterEnumType.LOYALTY,loyalty);
                    var field=new ArrayList<Card>(lands(p,"BBRRR"));
                    for(char k:mine.toCharArray())if(k!='-'){
                        field.add(k=='D'?creature(p,"Wyrm","Dragon",5,5):creature(p,"Ally"+k,"Soldier",k-'0',k-'0'));
                    }
                    field.add(host);
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    p.getZone(ZoneType.Library).setCards(lands(p,"BBB"));
                    p.getZone(ZoneType.Hand).setCards(lands(p,"BB"));
                    threats("3");
                    q.setLife(life,null);
                    var api=which==0?ApiType.Dig:which==1?ApiType.SacrificeAll:ApiType.EachDamage;
                    out.printf("%s S %d %s %d %d %d %d ",mode,loyalty,mine,life,window,which,seed);
                    decide(out,ability(host,api),seed);
                }
                // Other gates: SelfDamage, OppAtTenLife, PingAfterAttack,
                // NinThePainArtist and WildHunt.
                var files=List.of("fireslinger","hidetsugus_second_rite","chandra_fire_of_kaladesh_chandra_roaring_flame","nin_the_pain_artist","master_of_the_wild_hunt");
                for(int card=0;card<files.size();card++)
                for(String board:List.of("-","1","3"))
                for(int mine:new int[]{3,10,20})
                for(int life:new int[]{3,10,20})
                for(int window=0;window<4;window++)
                for(int wolves=0;wolves<(card==4?3:1);wolves++)
                for(int seed=0;seed<4;seed++){
                    start(window);
                    var host=load(p,files.get(card));
                    var field=new ArrayList<Card>(lands(p,"UURRR"));
                    var hand=new ArrayList<Card>(lands(p,"RRR"));
                    if(card==1)hand.add(0,host);
                    else{
                        host.setSickness(false);
                        field.add(host);
                    }
                    for(int i=0;i<wolves;i++)field.add(creature(p,"Wolf","Wolf",2,2));
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    p.getZone(ZoneType.Hand).setCards(hand);
                    threats(board);
                    p.setLife(mine,null);
                    q.setLife(life,null);
                    out.printf("%s G %d %s %d %d %d %d %d ",mode,card,board,mine,life,window,wolves,seed);
                    decide(out,ability(host,ApiType.DealDamage),seed);
                }
            }
        }
    }
}
