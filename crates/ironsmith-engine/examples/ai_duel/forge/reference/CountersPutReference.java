// SPDX-License-Identifier: GPL-3.0-or-later
// CountersPutAi special logics on Forge card scripts: PayEnergyConservatively
// (Bristling Hydra, Longtusk Cub), MarkOppCreature (Tetzimoc),
// NoCounterOfType (Tempered Veteran) and the DontMoveCounterIfLethal
// Graft preference (Sporeback Troll, with Simic Initiate as the plain Graft).
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.ability.AbilityKey;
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

public class CountersPutReference extends ControlReference {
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
        var game=new Game(entries,rules,new Match(rules,entries,"CountersPut"));
        game.setAge(GameStage.Play);
        return game;
    }

    static Card body(Player p,int n){
        var c=fixture(p,false,n,n,"");
        c.setSickness(false);
        return c;
    }

    static SpellAbility counterAbility(Card c,int nth){
        int k=0;
        for(var sa:c.getSpellAbilities()){
            if(sa.getApi()==forge.game.ability.ApiType.PutCounter&&k++==nth)return sa;
        }
        throw new AssertionError(c.getName());
    }

    static void removal(Game game,Player q,Card target,int damage){
        var spell=fixture(q,false,0,0,"");
        spell.setType(CardType.parse("Instant",false));
        var burn=forge.game.ability.AbilityFactory.getAbility("SP$ DealDamage | ValidTgts$ Creature | NumDmg$ "+damage+" | Cost$ R | SpellDescription$ Test",spell);
        burn.setActivatingPlayer(q);
        burn.getTargets().add(target);
        game.getStack().add(burn);
    }

    public static void main(String[] args)throws Exception{
        res=args[0];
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
            for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                energy(out,mode);
                mark(out,mode);
                veteran(out,mode);
                graft(out,mode);
            }
        }
    }

    // Windows: 0 our main 1, 1 our declare blockers attacking unblocked,
    // 2 our declare blockers attacking and blocked, 3 their declare blockers
    // with the source blocking, 4 our main 2, 5 their end step, 6 and 7
    // their main 1 with 3 or 4 damage to the source on the stack.
    static void energy(PrintWriter out,String mode){
        for(int which=0;which<2;which++)
        for(int window=0;window<8;window++)
        for(int size:new int[]{2,5})
        for(int energy=0;energy<=7;energy++)
        for(int seed=0;seed<4;seed++){
            var game=game();
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            var unit=load(p,which==0?"bristling_hydra":"longtusk_cub");
            unit.setSickness(false);
            var other=body(q,size);
            p.getZone(ZoneType.Battlefield).setCards(List.of(unit));
            q.getZone(ZoneType.Battlefield).setCards(List.of(other));
            boolean own=window<3||window==4;
            var step=switch(window){
                case 0,6,7 -> PhaseType.MAIN1;
                case 1,2,3 -> PhaseType.COMBAT_DECLARE_BLOCKERS;
                case 4 -> PhaseType.MAIN2;
                default -> PhaseType.END_OF_TURN;
            };
            game.getPhaseHandler().devModeSet(step,own?p:q,false,7);
            if(window>=1&&window<=3){
                var combat=new Combat(own?p:q);
                game.getPhaseHandler().setCombat(combat);
                var attacker=own?unit:other;
                combat.addAttacker(attacker,own?q:p);
                if(window>=2){
                    combat.addBlocker(attacker,own?other:unit);
                    combat.setBlocked(attacker,true);
                }
            }
            if(window>=6)removal(game,q,unit,window-3);
            p.setCounters(CounterEnumType.ENERGY,energy);
            var sa=counterAbility(unit,0);
            sa.setActivatingPlayer(p);
            int need=sa.getPayCosts().getCostEnergy().convertAmount();
            if(energy<need)continue; // the engine does not offer an unpayable cost
            MyRandom.setRandom(new Random(seed));
            boolean play=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
            out.printf("E %s %d %d %d %d %d %d%n",mode,which,window,size,energy,seed,play?1:0);
        }
    }

    // Tetzimoc in hand. Windows: 0 our main 1, 1 our main 2, 2 our end
    // step, 3 their end step. Opposing boards list creature sizes, with p
    // marking a prey counter on the preceding creature.
    static void mark(PrintWriter out,String mode){
        for(int window=0;window<4;window++)
        for(String board:List.of("-","3","3p","35","3p5","35p","3p5p"))
        for(int seed=0;seed<4;seed++){
            var game=game();
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            var tetzimoc=load(p,"tetzimoc_primal_death");
            p.getZone(ZoneType.Hand).setCards(List.of(tetzimoc));
            var theirs=new ArrayList<Card>();
            for(char k:board.toCharArray()){
                if(k=='-')continue;
                if(k=='p')theirs.get(theirs.size()-1).setCounters(CounterEnumType.PREY,1);
                else theirs.add(body(q,k-'0'));
            }
            q.getZone(ZoneType.Battlefield).setCards(theirs);
            var step=switch(window){
                case 0 -> PhaseType.MAIN1;
                case 1 -> PhaseType.MAIN2;
                default -> PhaseType.END_OF_TURN;
            };
            game.getPhaseHandler().devModeSet(step,window==3?q:p,false,7);
            var sa=counterAbility(tetzimoc,0);
            sa.setActivatingPlayer(p);
            sa.resetTargets();
            MyRandom.setRandom(new Random(seed));
            boolean play=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
            int target=play?theirs.indexOf(sa.getTargets().getFirstTargetedCard()):-1;
            out.printf("M %s %d %s %d %d%n",mode,window,board,seed,target);
        }
    }

    // Tempered Veteran's two abilities. Our creatures: the Veteran, a 2/2
    // and a 4/4; bits of counters give which of them has a +1/+1 counter.
    // Windows: 0 our main 1, 1 our main 2, 2 their end step, 3 their main 1
    // with 2 damage to the 2/2 on the stack.
    static void veteran(PrintWriter out,String mode){
        for(int ability=0;ability<2;ability++)
        for(int window=0;window<4;window++)
        for(int counters=0;counters<8;counters++)
        for(int seed=0;seed<4;seed++){
            var game=game();
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            var vet=load(p,"tempered_veteran");
            vet.setSickness(false);
            var mine=new ArrayList<>(List.of(vet,body(p,2),body(p,4)));
            for(int i=0;i<3;i++)if((counters>>i&1)!=0)mine.get(i).setCounters(CounterEnumType.P1P1,1);
            p.getZone(ZoneType.Battlefield).setCards(mine);
            q.getZone(ZoneType.Battlefield).setCards(List.of(body(q,3)));
            var step=switch(window){
                case 0,3 -> PhaseType.MAIN1;
                case 1 -> PhaseType.MAIN2;
                default -> PhaseType.END_OF_TURN;
            };
            game.getPhaseHandler().devModeSet(step,window>=2?q:p,false,7);
            if(window==3)removal(game,q,mine.get(1),2);
            var sa=counterAbility(vet,ability);
            sa.setActivatingPlayer(p);
            sa.resetTargets();
            MyRandom.setRandom(new Random(seed));
            boolean play=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
            int target=play?mine.indexOf(sa.getTargets().getFirstTargetedCard()):-1;
            out.printf("V %s %d %d %d %d %d %d%n",mode,ability,window,counters,seed,play?1:0,target);
        }
    }

    // Graft triggers. Entering: 0 our 1/1, 1 our 3/3, 2 their 2/2.
    static void graft(PrintWriter out,String mode){
        for(int which=0;which<2;which++)
        for(int counters=1;counters<=3;counters++)
        for(int entering=0;entering<3;entering++)
        for(int seed=0;seed<4;seed++){
            var game=game();
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,7);
            var host=load(p,which==0?"sporeback_troll":"simic_initiate");
            host.setSickness(false);
            host.setCounters(CounterEnumType.P1P1,counters);
            var other=body(entering==2?q:p,entering==1?3:entering==2?2:1);
            p.getZone(ZoneType.Battlefield).setCards(entering==2?List.of(host):List.of(host,other));
            q.getZone(ZoneType.Battlefield).setCards(entering==2?List.of(other):List.of());
            var trigger=host.getTriggers().stream().filter(t->t.getMode()==TriggerType.ChangesZone).findFirst().get();
            var sa=trigger.ensureAbility();
            sa.setActivatingPlayer(p);
            sa.setTriggeringObject(AbilityKey.Card,other);
            MyRandom.setRandom(new Random(seed));
            boolean play=SpellApiToAi.Converter.get(sa).doTrigger(p,sa,false);
            out.printf("G %s %d %d %d %d %d%n",mode,which,counters,entering,seed,play?1:0);
        }
    }
}
