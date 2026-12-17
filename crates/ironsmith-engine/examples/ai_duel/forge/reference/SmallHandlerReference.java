// SPDX-License-Identifier: GPL-3.0-or-later
// BecomesBlockedAi, MustBlockAi, ClashAi, BranchAi, VentureAi, LearnAi and
// RestartGameAi on synthetic boards. Dungeon rooms are read from Forge's
// token scripts in the harness only; the port compiles its own dungeons.
import forge.ai.*;
import forge.ai.ability.*;
import forge.card.*;
import forge.game.*;
import forge.game.ability.AbilityKey;
import forge.game.ability.ApiType;
import forge.game.card.Card;
import forge.game.card.CardCollection;
import forge.game.card.CounterEnumType;
import forge.game.combat.Combat;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.spellability.SpellAbility;
import forge.game.trigger.WrappedAbility;
import forge.game.trigger.Trigger;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.*;

public class SmallHandlerReference extends ControlReference {
    static final List<String> PROFILES=List.of("Default","Cautious","Reckless","Experimental");

    static Card script(Player owner,String... lines){
        var all=new ArrayList<>(List.of(lines));
        all.add("Oracle:Test.");
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(all),"TST",CardRarity.Common),owner);
    }

    // Digits are vanilla n/n creatures with mana value 3. Letters add a keyword
    // or a status: t 4/4 trample, d 1/1 deathtouch, x 3/3 tapped, y 1/1 tapped.
    static List<Card> creatures(Player owner,String group){
        var out=new ArrayList<Card>();
        for(char k:group.toCharArray()){
            if(k=='-')continue;
            Card c=switch(k){
                case 't'->fixture(owner,false,4,4,"Trample");
                case 'd'->fixture(owner,false,1,1,"Deathtouch");
                case 'x'->fixture(owner,false,3,3,"");
                case 'y'->fixture(owner,false,1,1,"");
                default->fixture(owner,false,k-'0',k-'0',"");
            };
            c.setSickness(false);
            if(k=='x'||k=='y')c.setTapped(true);
            out.add(c);
        }
        return out;
    }

    static Game game(int players){
        var entries=new ArrayList<forge.game.player.RegisteredPlayer>();
        for(int i=0;i<players;i++)entries.add(registered("ABC".substring(i,i+1)));
        var rules=new GameRules(GameType.Constructed);
        var game=new Game(entries,rules,new Match(rules,entries,"Small"));
        game.setAge(GameStage.Play);
        return game;
    }

    static SpellAbility ability(Card host,ApiType api){
        return host.getSpellAbilities().stream().filter(a->a.getApi()==api).findFirst().get();
    }

    static int index(List<Card> list,Card c){
        return c==null?-1:list.indexOf(c);
    }

    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        CardType.Constant.BASIC_TYPES.add("Forest");
        CardType.Constant.SPELL_TYPES.add("Lesson");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        try(var out=new PrintWriter(args[1])){
            for(String mode:PROFILES){
                profile=mode;
                becomesBlocked(out);
                mustBlock(out);
                provoke(out);
                clashPlayer(out);
                clashTarget(out);
                branchCounter(out);
                tgtAttacker(out);
                rooms(out,args[0]);
                dungeons(out,args[0]);
                learn(out);
                restart(out);
            }
        }
    }

    static void becomesBlocked(PrintWriter out){
        var phases=List.of(PhaseType.MAIN1,PhaseType.COMBAT_DECLARE_ATTACKERS,PhaseType.COMBAT_DECLARE_BLOCKERS);
        for(int phase=0;phase<3;phase++)for(int active=0;active<2;active++)
        for(String board:List.of("-","2","t","2t","13","t5","4t1")){
            var game=game(2);
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            game.getPhaseHandler().devModeSet(phases.get(phase),active==0?p:q,false,7);
            var runner=script(p,"Name:Trap Runner","ManaCost:2 W W","Types:Creature Human Soldier","PT:2/3",
                "A:AB$ BecomesBlocked | Cost$ T | ValidTgts$ Creature.attacking+unblocked | ActivationPhases$ Declare Blockers->EndCombat | ActivationAfterBlockers$ True | SpellDescription$ Block.");
            runner.setSickness(false);
            p.getZone(ZoneType.Battlefield).setCards(List.of(runner));
            var theirs=creatures(q,board);
            q.getZone(ZoneType.Battlefield).setCards(theirs);
            if(phase>0){
                var combat=new Combat(active==0?p:q);
                if(active==1)for(var c:theirs)combat.addAttacker(c,p);
                // Blockers have been declared: every attacker stayed unblocked.
                if(active==1&&phase==2)for(var c:theirs)combat.setBlocked(c,false);
                game.getPhaseHandler().setCombat(combat);
            }
            var sa=ability(runner,ApiType.BecomesBlocked);
            sa.setActivatingPlayer(p);
            sa.resetTargets();
            MyRandom.setRandom(new Random(7));
            boolean play=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
            out.printf("B %s %d %d %s %d %d%n",profile,phase,active,board,play?1:0,play?index(theirs,sa.getTargetCard()):-1);
        }
    }

    static void mustBlock(PrintWriter out){
        for(int kind=0;kind<2;kind++)for(int attacking=0;attacking<2;attacking++)for(int used=0;used<2;used++)
        for(String board:List.of("-","1","13","5","2x","d","4","123")){
            var game=game(2);
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            game.getPhaseHandler().devModeSet(PhaseType.COMBAT_DECLARE_ATTACKERS,p,false,7);
            var source=kind==0
                ?script(p,"Name:Tangle Angler","ManaCost:3 G","Types:Creature Phyrexian Horror","PT:1/5","K:Infect",
                    "A:AB$ MustBlock | Cost$ G | ValidTgts$ Creature | AILogic$ AllowNonLethal | SpellDescription$ Lure.")
                :script(p,"Name:Lure Probe","ManaCost:3 G","Types:Creature Beast","PT:4/4",
                    "A:AB$ MustBlock | Cost$ G | ValidTgts$ Creature | SpellDescription$ Lure.");
            source.setSickness(false);
            p.getZone(ZoneType.Battlefield).setCards(List.of(source));
            var theirs=creatures(q,board);
            q.getZone(ZoneType.Battlefield).setCards(theirs);
            var combat=new Combat(p);
            if(attacking==1)combat.addAttacker(source,q);
            game.getPhaseHandler().setCombat(combat);
            var sa=ability(source,ApiType.MustBlock);
            sa.setActivatingPlayer(p);
            if(used==1)source.addAbilityActivated(sa);
            sa.resetTargets();
            MyRandom.setRandom(new Random(7));
            boolean play=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
            out.printf("M %s %d %d %d %s %d %d%n",profile,kind,attacking,used,board,play?1:0,play?index(theirs,sa.getTargetCard()):-1);
        }
    }

    static void provoke(PrintWriter out){
        for(String board:List.of("-","1","13","y","4","2y","d","1y","x"))for(int life:new int[]{20,3}){
            var game=game(2);
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            game.getPhaseHandler().devModeSet(PhaseType.COMBAT_DECLARE_ATTACKERS,p,false,7);
            q.setLife(life,null);
            var source=script(p,"Name:Provoke Probe","ManaCost:2 W","Types:Creature Soldier","PT:3/3","K:Provoke");
            source.setSickness(false);
            p.getZone(ZoneType.Battlefield).setCards(List.of(source));
            var theirs=creatures(q,board);
            q.getZone(ZoneType.Battlefield).setCards(theirs);
            var combat=new Combat(p);
            combat.addAttacker(source,q);
            game.getPhaseHandler().setCombat(combat);
            Trigger trigger=source.getTriggers().iterator().next();
            var sa=trigger.ensureAbility();
            sa.setActivatingPlayer(p);
            sa.setTriggeringObject(AbilityKey.DefendingPlayer,q);
            sa.setTriggeringObject(AbilityKey.Attacker,source);
            sa.resetTargets();
            MyRandom.setRandom(new Random(7));
            boolean play=SpellApiToAi.Converter.get(sa).doTrigger(p,sa,false);
            out.printf("P %s %s %d %d %d%n",profile,board,life,play?1:0,play?index(theirs,sa.getTargetCard()):-1);
        }
    }

    // Library states: e is empty, a digit is the mana value of the top card.
    static void clashPlayer(PrintWriter out){
        for(String mine:List.of("e","1","3","5"))for(int visible=0;visible<2;visible++)
        for(String first:List.of("e","2","4"))for(String second:List.of("e","2","4")){
            if(mine.equals("e")&&visible==1)continue;
            var game=game(3);
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            var r=game.getPlayers().get(2);
            game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,7);
            String[] states={mine,first,second};
            var players=List.of(p,q,r);
            for(int i=0;i<3;i++){
                var owner=players.get(i);
                if(states[i].equals("e")){
                    owner.getZone(ZoneType.Library).setCards(List.of());
                }else{
                    var top=CurveReference.card(owner,states[i].charAt(0)-'0');
                    owner.getZone(ZoneType.Library).setCards(List.of(top,CurveReference.card(owner,1)));
                    if(i==0&&visible==1)top.addMayLookTemp(p);
                }
            }
            var host=script(p,"Name:Clash Probe","ManaCost:1 R","Types:Sorcery","A:SP$ Clash | SpellDescription$ Clash.");
            var sa=host.getFirstSpellAbility();
            sa.setActivatingPlayer(p);
            MyRandom.setRandom(new Random(7));
            var chosen=new ClashAiProbe().pick(p,sa,List.of(q,r));
            out.printf("C %s %s %d %s %s %d%n",profile,mine,visible,first,second,chosen==null?-1:List.of(q,r).indexOf(chosen));
        }
    }

    static class ClashAiProbe extends ClashAi{
        Player pick(Player ai,SpellAbility sa,List<Player> options){
            return chooseSinglePlayer(ai,sa,options,null);
        }
    }

    static void clashTarget(PrintWriter out){
        for(int onfield=0;onfield<2;onfield++)for(String mine:List.of("-","1","5","4t"))
        for(String theirs:List.of("-","2","52","d3")){
            var game=game(2);
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            game.getPhaseHandler().devModeSet(PhaseType.COMBAT_DECLARE_ATTACKERS,p,false,7);
            var source=script(p,"Name:Springjack Knight","ManaCost:2 W","Types:Creature Kithkin Knight","PT:2/1",
                "T:Mode$ Attacks | ValidCard$ Card.Self | Execute$ TrigClash | TriggerDescription$ Clash.",
                "SVar:TrigClash:DB$ Clash | ValidTgts$ Creature | WinSubAbility$ DBPump",
                "SVar:DBPump:DB$ Pump | Defined$ Targeted | KW$ Double Strike");
            source.setSickness(false);
            var all=new ArrayList<Card>();
            if(onfield==1)all.add(source);
            all.addAll(creatures(p,mine));
            p.getZone(ZoneType.Battlefield).setCards(new ArrayList<>(all));
            if(onfield==0)p.getZone(ZoneType.Graveyard).setCards(List.of(source));
            var opposing=creatures(q,theirs);
            q.getZone(ZoneType.Battlefield).setCards(opposing);
            all.addAll(opposing);
            p.getZone(ZoneType.Library).setCards(List.of(CurveReference.card(p,2)));
            q.getZone(ZoneType.Library).setCards(List.of(CurveReference.card(q,2)));
            Trigger trigger=source.getTriggers().iterator().next();
            var sa=trigger.ensureAbility();
            sa.setActivatingPlayer(p);
            sa.resetTargets();
            MyRandom.setRandom(new Random(7));
            boolean play=SpellApiToAi.Converter.get(sa).doTrigger(p,sa,true);
            out.printf("S %s %d %s %s %d %d%n",profile,onfield,mine,theirs,play?1:0,index(all,sa.getTargetCard()));
        }
    }

    static void branchCounter(PrintWriter out){
        for(int kind=0;kind<2;kind++)for(int condition=0;condition<2;condition++)
        for(int lands=1;lands<=2;lands++)for(int cost:new int[]{1,2,3,5})for(int seed=0;seed<4;seed++){
            var game=game(2);
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            game.getPhaseHandler().devModeSet(PhaseType.MAIN1,q,false,6);
            var host=kind==0
                ?script(p,"Name:Bring the Ending","ManaCost:1 U","Types:Instant",
                    "A:SP$ Branch | BranchConditionSVar$ X | TargetType$ Spell | TgtZone$ Stack | ValidTgts$ Card | BranchConditionSVarCompare$ GE3 | TrueSubAbility$ Counter | FalseSubAbility$ CounterUnless | AILogic$ BranchCounter | SpellDescription$ Counter.",
                    "SVar:CounterUnless:DB$ Counter | Defined$ Targeted | UnlessCost$ 2",
                    "SVar:Counter:DB$ Counter | Defined$ Targeted",
                    "SVar:X:TargetedController$Counters.Poison")
                :script(p,"Name:Anticognition","ManaCost:1 U","Types:Instant",
                    "A:SP$ Branch | BranchConditionSVar$ X | TargetType$ Spell | TgtZone$ Stack | ValidTgts$ Creature,Planeswalker | BranchConditionSVarCompare$ GE8 | TrueSubAbility$ CounterScry | FalseSubAbility$ CounterUnless | AILogic$ BranchCounter | SpellDescription$ Counter.",
                    "SVar:CounterUnless:DB$ Counter | Defined$ Targeted | UnlessCost$ 2",
                    "SVar:CounterScry:DB$ Counter | Defined$ Targeted | SubAbility$ DBScry",
                    "SVar:DBScry:DB$ Scry | ScryNum$ 2",
                    "SVar:X:PlayerCountOpponents$HighestCardsInGraveyard");
            p.getZone(ZoneType.Hand).setCards(List.of(host));
            var field=new ArrayList<Card>();
            for(int i=0;i<lands;i++)field.add(LandReference.land(q,4));
            q.getZone(ZoneType.Battlefield).setCards(field);
            if(condition==1){
                if(kind==0)q.setCounters(CounterEnumType.POISON,3);
                else{
                    var grave=new ArrayList<Card>();
                    for(int i=0;i<8;i++)grave.add(CurveReference.card(q,0));
                    q.getZone(ZoneType.Graveyard).setCards(grave);
                }
            }
            var spell=CurveReference.card(q,cost);
            q.getZone(ZoneType.Hand).setCards(List.of(spell));
            var cast=spell.getFirstSpellAbility();
            cast.setActivatingPlayer(q);
            game.getStack().add(cast);
            var sa=host.getFirstSpellAbility();
            sa.setActivatingPlayer(p);
            MyRandom.setRandom(new Random(seed));
            boolean play=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
            out.printf("R %s %d %d %d %d %d %d%n",profile,kind,condition,lands,cost,seed,play?1:0);
        }
    }

    static void tgtAttacker(PrintWriter out){
        for(int active=0;active<2;active++)for(String attackers:List.of("1","13","t3","31","d2","5t")){
            var game=game(2);
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            game.getPhaseHandler().devModeSet(PhaseType.COMBAT_DECLARE_ATTACKERS,active==0?p:q,false,7);
            var source=script(p,"Name:Rampaging Geoderm","ManaCost:2 R G","Types:Creature Dinosaur Beast","PT:3/3","K:Trample","K:Haste",
                "T:Mode$ AttackersDeclared | AttackingPlayer$ You | Execute$ TrigPump | TriggerZones$ Battlefield | TriggerDescription$ Pump.",
                "SVar:TrigPump:DB$ Branch | ValidTgts$ Creature.attacking | BranchConditionSVar$ X | TrueSubAbility$ PutCounter | FalseSubAbility$ Pump | AILogic$ TgtAttacker",
                "SVar:PutCounter:DB$ PutCounter | Defined$ Targeted | CounterType$ P1P1",
                "SVar:Pump:DB$ Pump | Defined$ Targeted | NumAtt$ +1 | NumDef$ +1",
                "SVar:X:Targeted$Valid Card.attackingBattle");
            source.setSickness(false);
            var owner=active==0?p:q;
            var list=creatures(owner,attackers);
            owner.getZone(ZoneType.Battlefield).setCards(list);
            p.getZone(ZoneType.Battlefield).add(source);
            var combat=new Combat(owner);
            for(var c:list)combat.addAttacker(c,active==0?q:p);
            game.getPhaseHandler().setCombat(combat);
            Trigger trigger=source.getTriggers().iterator().next();
            var sa=trigger.ensureAbility();
            sa.setActivatingPlayer(p);
            sa.resetTargets();
            MyRandom.setRandom(new Random(7));
            boolean play=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
            out.printf("A %s %d %s %d %d%n",profile,active,attackers,play?1:0,index(list,sa.getTargetCard()));
        }
    }

    static Card dungeon(Player owner,String res,String file)throws Exception{
        var rules=CardRules.fromScript(Files.readAllLines(Path.of(res,"tokenscripts",file+".txt")));
        return Card.fromPaperCard(new PaperCard(rules,"TST",CardRarity.Common),owner);
    }

    static void rooms(PrintWriter out,String res)throws Exception{
        var cases=List.of(
            new String[]{"lost_mine_of_phandelver","Goblin Lair"},
            new String[]{"lost_mine_of_phandelver","Mine Tunnels"},
            new String[]{"tomb_of_annihilation","Trapped Entry"});
        for(var c:cases)for(int turn=0;turn<2;turn++)for(String mine:List.of("-","2"))
        for(String theirs:List.of("-","3"))for(int seed=0;seed<4;seed++){
            var game=game(2);
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            game.getPhaseHandler().devModeSet(PhaseType.MAIN2,turn==0?p:q,false,7);
            p.getZone(ZoneType.Battlefield).setCards(creatures(p,mine));
            q.getZone(ZoneType.Battlefield).setCards(creatures(q,theirs));
            var host=script(p,"Name:Venture Probe","ManaCost:1","Types:Sorcery","A:SP$ Venture | SpellDescription$ Venture.");
            var venture=host.getFirstSpellAbility();
            venture.setActivatingPlayer(p);
            var d=dungeon(p,res,c[0]);
            p.getZone(ZoneType.Command).setCards(List.of(d));
            String next="";
            for(Trigger t:d.getTriggers()){
                var roomSA=t.getOverridingAbility();
                if(roomSA.getParam("RoomName").equals(c[1]))next=roomSA.getParam("NextRoomName");
            }
            var candidates=new ArrayList<SpellAbility>();
            var names=new ArrayList<String>();
            for(String name:next.split(",")){
                for(Trigger t:d.getTriggers()){
                    var roomSA=t.getOverridingAbility();
                    if(roomSA.getParam("RoomName").equals(name)){
                        candidates.add(new WrappedAbility(t,roomSA,p));
                        names.add(name);
                        break;
                    }
                }
            }
            if(candidates.size()!=2)throw new AssertionError(c[1]+" "+next);
            var ai=((PlayerControllerAi)p.getController()).getAi();
            var viable=new StringBuilder();
            for(var room:candidates){
                room.setActivatingPlayer(p);
                viable.append(ai.canPlaySa(room)==AiPlayDecision.WillPlay?'1':'0');
            }
            MyRandom.setRandom(new Random(seed));
            var chosen=new VentureAi().chooseSingleSpellAbility(p,venture,candidates,Map.of());
            out.printf("V %s %s %s %d %s %s %d %s %d%n",profile,c[0],c[1].replace(' ','_'),turn,mine,theirs,seed,viable,candidates.indexOf(chosen));
        }
    }

    static void dungeons(PrintWriter out,String res)throws Exception{
        for(int life:new int[]{1,2,3,4,5,6,20})for(int theirs:new int[]{1,20})for(int seed=0;seed<4;seed++){
            var game=game(2);
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,7);
            p.setLife(life,null);
            q.setLife(theirs,null);
            var host=script(p,"Name:Venture Probe","ManaCost:1","Types:Sorcery","A:SP$ Venture | SpellDescription$ Venture.");
            var venture=host.getFirstSpellAbility();
            venture.setActivatingPlayer(p);
            var faces=new ArrayList<ICardFace>();
            for(String file:List.of("dungeon_of_the_mad_mage","lost_mine_of_phandelver","tomb_of_annihilation")){
                faces.add(CardRules.fromScript(Files.readAllLines(Path.of(res,"tokenscripts",file+".txt"))).getMainPart());
            }
            var names=faces.stream().map(ICardFace::getName).toList();
            MyRandom.setRandom(new Random(seed));
            var chosen=new VentureAi().chooseCardFace(p,venture,faces);
            out.printf("D %s %d %d %d %d%n",profile,life,theirs,seed,names.indexOf(chosen.getName()));
        }
    }

    // Lessons are sorceries with the listed mana values. The hand holds
    // n/n creatures with mana value n, and 0 is a basic land.
    static void learn(PrintWriter out){
        for(String lessons:List.of("-","2","13","31"))for(String hand:List.of("-","0","3","05","500","24")){
            var game=game(2);
            var p=game.getPlayers().get(0);
            game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,7);
            var source=script(p,"Name:Eyetwitch","ManaCost:B","Types:Creature Eye Bat","PT:1/1","K:Flying",
                "T:Mode$ ChangesZone | Origin$ Battlefield | Destination$ Graveyard | ValidCard$ Card.Self | Execute$ TrigLearn | TriggerDescription$ Learn.",
                "SVar:TrigLearn:DB$ Learn");
            p.getZone(ZoneType.Graveyard).setCards(List.of(source));
            var options=new CardCollection();
            var side=new ArrayList<Card>();
            for(char k:lessons.toCharArray()){
                if(k=='-')continue;
                side.add(script(p,"Name:Lesson "+k,"ManaCost:"+k,"Types:Sorcery Lesson","A:SP$ Draw | SpellDescription$ Draw."));
            }
            p.getZone(ZoneType.Sideboard).setCards(side);
            var held=new ArrayList<Card>();
            for(char k:hand.toCharArray()){
                if(k=='-')continue;
                held.add(CurveReference.card(p,k-'0'));
            }
            p.getZone(ZoneType.Hand).setCards(held);
            options.addAll(side);
            options.addAll(held);
            Trigger trigger=source.getTriggers().iterator().next();
            var sa=trigger.ensureAbility();
            sa.setActivatingPlayer(p);
            MyRandom.setRandom(new Random(7));
            var chosen=LearnAi.chooseCardToLearn(options,p,sa);
            out.printf("L %s %s %s %d%n",profile,lessons,hand,chosen==null?-1:options.indexOf(chosen));
        }
    }

    // The pile lists the mana values of the exiled cards; a is an Aura.
    static void restart(PrintWriter out){
        for(String pile:List.of("-","9","55555","7a7a7","77777","5a555","88888"))for(String theirs:List.of("-","55"))
        for(int life:new int[]{20,4}){
            var game=game(2);
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,7);
            p.setLife(life,null);
            var karn=script(p,"Name:Karn Liberated","ManaCost:7","Types:Legendary Planeswalker Karn","Loyalty:6",
                "A:AB$ RestartGame | Cost$ SubCounter<14/LOYALTY> | Planeswalker$ True | Ultimate$ True | RestrictFromZone$ Exile | RestrictFromValid$ Card.!ExiledWithSource,Spell,Card.Aura | SubAbility$ ReturnFromExile | SpellDescription$ Restart.",
                "SVar:ReturnFromExile:DB$ ChangeZoneAll | ChangeType$ Permanent.nonAura+ExiledWithSource | Origin$ Exile | Destination$ Battlefield | GainControl$ True");
            karn.setCounters(CounterEnumType.LOYALTY,14);
            p.getZone(ZoneType.Battlefield).setCards(List.of(karn));
            q.getZone(ZoneType.Battlefield).setCards(creatures(q,theirs));
            var exiled=new ArrayList<Card>();
            for(char k:pile.toCharArray()){
                if(k=='-')continue;
                Card c=k=='a'
                    ?script(q,"Name:Aura Probe","ManaCost:5","Types:Enchantment Aura","K:Enchant creature","A:SP$ Attach | Cost$ 5 | ValidTgts$ Creature | AILogic$ Pump")
                    :CurveReference.card(q,k-'0');
                exiled.add(c);
                karn.addRemembered(c);
            }
            q.getZone(ZoneType.Exile).setCards(exiled);
            var sa=ability(karn,ApiType.RestartGame);
            sa.setActivatingPlayer(p);
            MyRandom.setRandom(new Random(7));
            boolean play=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
            out.printf("K %s %s %s %d %d%n",profile,pile,theirs,life,play?1:0);
        }
    }
}
