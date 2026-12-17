// SPDX-License-Identifier: GPL-3.0-or-later
// PumpAi card logics on Forge card scripts: SwitchPT (Aeromoeba),
// Main1IfAble (Might of Old Krosa), MoveCounter of CountersPutAi (Spike
// Feeder and Spike Colony), PumpForTrample (Kenrith, the Returned King),
// SameName (Declaration in Stone) and SacOneEach (Vaevictis Asmadi, the
// Dire) through the trigger. Each row records the decision of
// canPlayWithSubs (or doTrigger) and the chosen targets.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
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

public class PumpLogicReference extends ControlReference {
    static String res;

    static Card load(Player p,String file){
        try{
            var lines=java.nio.file.Files.readAllLines(java.nio.file.Path.of(res,"cardsfolder",file.substring(0,1),file+".txt"));
            return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),p);
        }catch(java.io.IOException e){
            throw new RuntimeException(e);
        }
    }

    static Game game(){
        var entries=List.of(registered("A"),registered("B"));
        var rules=new GameRules(GameType.Constructed);
        var game=new Game(entries,rules,new Match(rules,entries,"PumpLogic"));
        game.setAge(GameStage.Play);
        return game;
    }

    static Card body(Player p,int power,int toughness){
        var c=fixture(p,false,power,toughness,"");
        c.setSickness(false);
        return c;
    }

    static List<Card> lands(Player p,String file,int n){
        var out=new ArrayList<Card>();
        for(int i=0;i<n;i++)out.add(load(p,file));
        return out;
    }

    static void burn(Game game,Player q,Card target,int damage){
        var spell=fixture(q,false,0,0,"");
        spell.setType(CardType.parse("Instant",false));
        var sa=forge.game.ability.AbilityFactory.getAbility("SP$ DealDamage | ValidTgts$ Creature | NumDmg$ "+damage+" | Cost$ R | SpellDescription$ Test",spell);
        sa.setActivatingPlayer(q);
        sa.getTargets().add(target);
        game.getStack().add(sa);
    }

    static SpellAbility ability(Card c,forge.game.ability.ApiType api){
        for(var sa:c.getSpellAbilities()){
            if(sa.getApi()==api)return sa;
        }
        throw new AssertionError(c.getName());
    }

    static void fight(Game game,Player attacking,Card attacker,Player defender,Card blocker){
        var combat=new Combat(attacking);
        game.getPhaseHandler().setCombat(combat);
        if(attacker==null)return;
        combat.addAttacker(attacker,defender);
        if(blocker!=null){
            combat.addBlocker(attacker,blocker);
            combat.setBlocked(attacker,true);
        }
    }

    public static void main(String[] args)throws Exception{
        res=args[0];
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        CardType.Constant.BASIC_TYPES.add("Forest");
        CardType.Constant.BASIC_TYPES.add("Mountain");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        try(var out=new PrintWriter(args[1])){
            for(String mode:List.of("Default","Cautious","Experimental","Reckless")){
                profile=mode;
                switchPT(out,mode);
                krosa(out,mode);
                spikes(out,mode);
                kenrith(out,mode);
                declaration(out,mode);
            }
            profile="Default";
            vaevictis(out);
        }
    }

    // Opposing creatures: none, 1/4, 4/1 and 3/3.
    static final int[][] SIZES={{},{1,4},{4,1},{3,3}};

    // S window board seed play. Aeromoeba with a land in hand to discard.
    // Windows: 0 our main 1, 1 our declare blockers with Aeromoeba
    // attacking (blocked when there is an opposing creature), 2 their
    // declare blockers with Aeromoeba blocking, 3 our main 2, 4 window 1
    // with 4 damage to Aeromoeba on the stack, 5 window 1 with 3 damage
    // to the opposing creature on the stack (skipped without one).
    static void switchPT(PrintWriter out,String mode){
        for(int window=0;window<6;window++)
        for(int board=0;board<SIZES.length;board++)
        for(int seed=0;seed<4;seed++){
            if(window==5&&SIZES[board].length==0)continue;
            var game=game();
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            var unit=load(p,"aeromoeba");
            unit.setSickness(false);
            var mine=new ArrayList<Card>(lands(p,"forest",6));
            mine.add(unit);
            p.getZone(ZoneType.Battlefield).setCards(mine);
            p.getZone(ZoneType.Hand).setCards(List.of(load(p,"forest")));
            Card other=null;
            if(SIZES[board].length>0){
                other=body(q,SIZES[board][0],SIZES[board][1]);
                q.getZone(ZoneType.Battlefield).setCards(List.of(other));
            }
            boolean own=window!=2;
            var phase=switch(window){
                case 0 -> PhaseType.MAIN1;
                case 1,2,4,5 -> PhaseType.COMBAT_DECLARE_BLOCKERS;
                default -> PhaseType.MAIN2;
            };
            game.getPhaseHandler().devModeSet(phase,own?p:q,false,7);
            if(window==1||window>=4)fight(game,p,unit,q,other);
            if(window==2)fight(game,q,other,p,other==null?null:unit);
            if(window==4)burn(game,q,unit,4);
            if(window==5)burn(game,q,other,3);
            var sa=ability(unit,forge.game.ability.ApiType.Pump);
            sa.setActivatingPlayer(p);
            MyRandom.setRandom(new Random(seed));
            boolean play=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
            out.printf("S %s %d %d %d %d%n",mode,window,board,seed,play?1:0);
        }
    }

    // K window board seed play target. Might of Old Krosa in hand and a
    // 2/2 of ours. Boards: none, a 3/3 or a 1/1. Windows: 0 our main 1,
    // 1 our declare blockers with the 2/2 attacking (blocked when there is
    // an opposing creature), 2 their main 1 with 2 damage to the 2/2 on
    // the stack, 3 our main 2. Targets: 0 the 2/2, 1 the opposing creature.
    static void krosa(PrintWriter out,String mode){
        int[] boards={0,3,1};
        for(int window=0;window<4;window++)
        for(int board=0;board<boards.length;board++)
        for(int seed=0;seed<4;seed++){
            var game=game();
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            var unit=body(p,2,2);
            var mine=new ArrayList<Card>(lands(p,"forest",6));
            mine.add(unit);
            p.getZone(ZoneType.Battlefield).setCards(mine);
            var spell=load(p,"might_of_old_krosa");
            p.getZone(ZoneType.Hand).setCards(List.of(spell));
            var all=new ArrayList<Card>(List.of(unit));
            Card other=null;
            if(boards[board]>0){
                other=body(q,boards[board],boards[board]);
                q.getZone(ZoneType.Battlefield).setCards(List.of(other));
                all.add(other);
            }
            boolean own=window!=2;
            var phase=switch(window){
                case 0,2 -> PhaseType.MAIN1;
                case 1 -> PhaseType.COMBAT_DECLARE_BLOCKERS;
                default -> PhaseType.MAIN2;
            };
            game.getPhaseHandler().devModeSet(phase,own?p:q,false,7);
            if(window==1)fight(game,p,unit,q,other);
            if(window==2)burn(game,q,unit,2);
            var sa=spell.getFirstSpellAbility();
            sa.setActivatingPlayer(p);
            MyRandom.setRandom(new Random(seed));
            boolean play=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
            int target=play?all.indexOf(sa.getTargetCard()):-1;
            out.printf("K %s %d %d %d %d %d%n",mode,window,board,seed,play?1:0,target);
        }
    }

    // F which window other seed play target. Spike Feeder (two counters)
    // or Spike Colony (four counters) and another creature of ours: none,
    // a 1/1, a 3/3 or a 6/6. Windows: 0 our main 1, 1 their end step,
    // 2 their main 1 with 3 damage to the Spike on the stack, 3 our main 2,
    // 4 their main 1 with 3 damage to the other creature on the stack.
    // Targets: 0 the Spike, 1 the other creature.
    static void spikes(PrintWriter out,String mode){
        int[] others={0,1,3,6};
        for(int which=0;which<2;which++)
        for(int window=0;window<5;window++)
        for(int other=0;other<others.length;other++)
        for(int seed=0;seed<4;seed++){
            if(window==4&&others[other]==0)continue;
            var game=game();
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            var spike=load(p,which==0?"spike_feeder":"spike_colony");
            spike.setSickness(false);
            spike.setCounters(CounterEnumType.P1P1,which==0?2:4);
            var mine=new ArrayList<Card>(lands(p,"forest",6));
            mine.add(spike);
            var all=new ArrayList<Card>(List.of(spike));
            Card friend=null;
            if(others[other]>0){
                friend=body(p,others[other],others[other]);
                mine.add(friend);
                all.add(friend);
            }
            p.getZone(ZoneType.Battlefield).setCards(mine);
            boolean own=window==0||window==3;
            var phase=switch(window){
                case 0,2,4 -> PhaseType.MAIN1;
                case 1 -> PhaseType.END_OF_TURN;
                default -> PhaseType.MAIN2;
            };
            game.getPhaseHandler().devModeSet(phase,own?p:q,false,7);
            if(window==2)burn(game,q,spike,3);
            if(window==4)burn(game,q,friend,3);
            var sa=ability(spike,forge.game.ability.ApiType.PutCounter);
            sa.setActivatingPlayer(p);
            MyRandom.setRandom(new Random(seed));
            boolean play=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
            int target=play?all.indexOf(sa.getTargetCard()):-1;
            out.printf("F %s %d %d %d %d %d %d%n",mode,which,window,other,seed,play?1:0,target);
        }
    }

    // T window board friend seed play. Kenrith with three Mountains,
    // optionally a summoning sick 3/3 of ours. Boards: none, a 2/2 or a
    // 7/7. Windows: 0 our main 1, 1 our declare blockers with Kenrith
    // attacking (blocked when there is an opposing creature), 2 their
    // declare blockers with Kenrith blocking, 3 our main 2.
    static void kenrith(PrintWriter out,String mode){
        int[] boards={0,2,7};
        for(int window=0;window<4;window++)
        for(int board=0;board<boards.length;board++)
        for(int friend=0;friend<2;friend++)
        for(int seed=0;seed<4;seed++){
            var game=game();
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            var king=load(p,"kenrith_the_returned_king");
            king.setSickness(false);
            var mine=new ArrayList<Card>(lands(p,"mountain",3));
            mine.add(king);
            if(friend==1){
                var sick=fixture(p,false,3,3,"");
                sick.setSickness(true);
                mine.add(sick);
            }
            p.getZone(ZoneType.Battlefield).setCards(mine);
            Card other=null;
            if(boards[board]>0){
                other=body(q,boards[board],boards[board]);
                q.getZone(ZoneType.Battlefield).setCards(List.of(other));
            }
            boolean own=window!=2;
            var phase=switch(window){
                case 0 -> PhaseType.MAIN1;
                case 1,2 -> PhaseType.COMBAT_DECLARE_BLOCKERS;
                default -> PhaseType.MAIN2;
            };
            game.getPhaseHandler().devModeSet(phase,own?p:q,false,7);
            if(window==1)fight(game,p,king,q,other);
            if(window==2)fight(game,q,other,p,other==null?null:king);
            var sa=ability(king,forge.game.ability.ApiType.PumpAll);
            sa.setActivatingPlayer(p);
            MyRandom.setRandom(new Random(seed));
            boolean play=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
            out.printf("T %s %d %d %d %d %d%n",mode,window,board,friend,seed,play?1:0);
        }
    }

    // D window board play target. Declaration in Stone in our main 1
    // (window 0) or our main 2 (window 1). The
    // opposing creatures are written as a name letter and a size; their
    // index is the target. A 2/2 of ours named a is always present.
    static final String[] NAMED={"-","a2","a2a2","a2b5","a3a3b5","b5a3a3","a1a1a1b4","c6a2a2a2","b4c1c1"};

    static void declaration(PrintWriter out,String mode){
        for(int window=0;window<2;window++)
        for(String board:NAMED){
            var game=game();
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            var spell=load(p,"declaration_in_stone");
            p.getZone(ZoneType.Hand).setCards(List.of(spell));
            var ours=body(p,2,2);
            ours.setName("a");
            var mine=new ArrayList<Card>(lands(p,"forest",6));
            mine.add(ours);
            p.getZone(ZoneType.Battlefield).setCards(mine);
            var theirs=new ArrayList<Card>();
            for(int i=0;i+1<board.length();i+=2){
                int n=board.charAt(i+1)-'0';
                var c=body(q,n,n);
                c.setName(String.valueOf(board.charAt(i)));
                theirs.add(c);
            }
            q.getZone(ZoneType.Battlefield).setCards(theirs);
            game.getPhaseHandler().devModeSet(window==0?PhaseType.MAIN1:PhaseType.MAIN2,p,false,7);
            var sa=spell.getFirstSpellAbility();
            sa.setActivatingPlayer(p);
            MyRandom.setRandom(new Random(0));
            boolean play=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
            int target=play?theirs.indexOf(sa.getTargetCard()):-1;
            out.printf("D %s %d %s %d %d%n",mode,window,board,play?1:0,target);
        }
    }

    // V ours theirs own opp. The attack trigger of Vaevictis Asmadi, the
    // Dire: the index of the chosen permanent of each player (Vaevictis is
    // our index 0), or -1.
    static void vaevictis(PrintWriter out){
        for(String b:List.of("-","1","5","15","L","1L","B","BL"))
        for(String a:List.of("-","1","4","14","L","4B","I")){
            var game=game();
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            game.getPhaseHandler().devModeSet(PhaseType.COMBAT_DECLARE_ATTACKERS,p,false,7);
            var dragon=load(p,"vaevictis_asmadi_the_dire");
            dragon.setSickness(false);
            var mine=new ArrayList<Card>();
            mine.add(dragon);
            mine.addAll(field(p,b));
            p.getZone(ZoneType.Battlefield).setCards(mine);
            var others=field(q,a);
            var each=dragon.getTriggers().stream().filter(t->t.getMode()==TriggerType.Attacks).findFirst().get().ensureAbility();
            each.setActivatingPlayer(p);
            MyRandom.setRandom(new Random(0));
            boolean play=SpellApiToAi.Converter.get(each).doTrigger(p,each,true);
            int own=-1,opp=-1;
            if(play)for(var c:each.getTargets().getTargetCards()){
                if(mine.contains(c))own=mine.indexOf(c);
                if(others.contains(c))opp=others.indexOf(c);
            }
            out.printf("V %s %s %d %d%n",b,a,own,opp);
        }
    }
}
