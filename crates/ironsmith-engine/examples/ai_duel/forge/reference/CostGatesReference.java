// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.card.CardCollection;
import forge.game.card.CounterEnumType;
import forge.game.combat.Combat;
import forge.game.cost.Cost;
import forge.game.phase.PhaseHandler;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.spellability.SpellAbility;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import forge.util.collect.FCollection;
import java.io.PrintWriter;
import java.util.*;

public class CostGatesReference extends ControlReference {
    // The SpellAbilityAi template without an API-specific override. A
    // false phase check stands in for a handler with a timing restriction.
    static class Gate extends SpellAbilityAi {
        boolean phases=true;
        @Override protected boolean checkPhaseRestrictions(Player ai,SpellAbility sa,PhaseHandler ph){return phases;}
        boolean play(Player ai,SpellAbility sa){return canPlayWithoutRestrict(ai,sa).willingToPlay();}
        boolean costs(Player ai,SpellAbility sa){return willPayCosts(ai,sa,sa.getPayCosts(),sa.getHostCard());}
        static boolean reusable(Player ai,SpellAbility sa){return playReusable(ai,sa);}
        boolean trigger(Player ai,SpellAbility sa){return doTriggerNoCost(ai,sa,true).willingToPlay();}
    }

    static final String[] COSTS={"PayLife<1>","PayLife<3>","PayLife<5>","Sac<1/Creature.Other/another creature>",
        "Sac<1/CARDNAME>","SubCounter<1/P1P1>","Discard<1/Card>","tapXType<1/Creature.Other/another creature>",
        "AddCounter<1/M1M1>","DamageYou<2>"};
    static final String[] UNLESS={"1","3","PayLife<2>","Sac<1/Creature>","Discard<1/Card>"};
    static final String[] REUSE={"T","1","T PayLife<1>","Sac<1/CARDNAME>","SubCounter<1/P1P1>"};

    static Card make(Player owner,String... lines){
        var all=new ArrayList<>(List.of(lines));
        all.add("Oracle:Test.");
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(all),"TST",CardRarity.Common),owner);
    }

    static Card piece(Player owner,char k){
        return switch(k){
            case 'T'->{
                var t=make(owner,"Name:Soldier","ManaCost:no cost","Types:Creature Soldier","PT:1/1");
                t.setGamePieceType(GamePieceType.TOKEN);
                yield t;
            }
            case 'L'->LandReference.land(owner,4);
            case '8'->make(owner,"Name:Giant","ManaCost:8","Types:Creature Giant","PT:8/8");
            default->CurveReference.card(owner,k-'0');
        };
    }

    static List<Card> pieces(Player owner,String group){
        var cards=new ArrayList<Card>();
        for(char k:group.toCharArray())if(k!='-')cards.add(piece(owner,k));
        return cards;
    }

    static Game game(){
        var entries=List.of(registered("A"),registered("B"));
        var rules=new GameRules(GameType.Constructed);
        var game=new Game(entries,rules,new Match(rules,entries,"CostGates"));
        game.setAge(GameStage.Play);
        return game;
    }

    // 0 own main 1, 1 opposing end step, 2 opposing declare blockers with
    // an unblocked 6/6 attacker, 3 own end step.
    static void phase(Game game,Player p,Player q,int phase){
        var step=switch(phase){
            case 0->PhaseType.MAIN1;
            case 2->PhaseType.COMBAT_DECLARE_BLOCKERS;
            default->PhaseType.END_OF_TURN;
        };
        game.getPhaseHandler().devModeSet(step,phase==1||phase==2?q:p,false,7);
        if(phase==2){
            var attacker=CurveReference.card(q,6);
            attacker.setSickness(false);
            q.getZone(ZoneType.Battlefield).setCards(List.of(attacker));
            var combat=new Combat(q);
            game.getPhaseHandler().setCombat(combat);
            combat.addAttacker(attacker,p);
        }else{
            q.getZone(ZoneType.Battlefield).setCards(List.of());
        }
    }

    static SpellAbility ability(Card host,String description){
        var sa=host.getSpellAbilities().stream().filter(a->description.equals(a.getParam("SpellDescription"))).findFirst().get();
        sa.setActivatingPlayer(host.getController());
        return sa;
    }

    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        CardType.Constant.BASIC_TYPES.add("Forest");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        var gate=new Gate();
        try(var out=new PrintWriter(args[1])){
            for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                // willPayCosts and the individual ComputerUtilCost checks.
                for(char body:new char[]{'2','c','C'})
                for(int life:new int[]{3,5,8,20})
                for(String others:List.of("-","T","2","5","T5","25"))
                for(String hand:List.of("-","3","L3","LL3","LLLLL3","L8"))
                for(int lands:new int[]{2,6})
                for(int phase=0;phase<4;phase++){
                    out.printf("C %s %c %d %s %s %d %d",mode,body,life,others,hand,lands,phase);
                    // Each cost has its own source. Every ability adds to
                    // the evaluation of the creature that has it.
                    for(int i=0;i<COSTS.length;i++){
                        var game=game();
                        var p=game.getPlayers().get(0);
                        var q=game.getPlayers().get(1);
                        var host=make(p,"Name:Probe","ManaCost:2","Types:Creature Probe",body=='c'?"PT:0/0":"PT:2/2",
                            "A:AB$ Pump | Cost$ "+COSTS[i]+" | Defined$ Self | NumAtt$ +1 | SpellDescription$ Pump.");
                        var field=new ArrayList<Card>();
                        field.add(host);
                        field.addAll(pieces(p,others));
                        for(int l=0;l<lands;l++)field.add(LandReference.land(p,4));
                        for(Card c:field)c.setSickness(false);
                        p.getZone(ZoneType.Battlefield).setCards(field);
                        p.getZone(ZoneType.Hand).setCards(pieces(p,hand));
                        if(body!='2')host.setCounters(CounterEnumType.P1P1,body=='c'?1:2);
                        p.setLife(life,null);
                        phase(game,p,q,phase);
                        var sa=ability(host,"Pump.");
                        var cost=sa.getPayCosts();
                        MyRandom.setRandom(new Random(7));
                        boolean ok=switch(i){
                            case 7->ComputerUtilCost.checkTapTypeCost(p,cost,host,sa,new CardCollection());
                            case 8->ComputerUtilCost.checkAddM1M1CounterCost(cost,host);
                            case 9->ComputerUtilCost.checkDamageCost(p,cost,host,4,sa);
                            default->gate.costs(p,sa);
                        };
                        out.print(ok?" 1":" 0");
                    }
                    out.println();
                }
                // willPayUnlessCost and PlayerControllerAi.payCostToPreventEffect.
                for(int mine=0;mine<2;mine++)for(int several=0;several<2;several++)
                for(int k=0;k<UNLESS.length;k++)
                for(int life:new int[]{3,5,20})
                for(String others:List.of("-","T","5"))
                for(String hand:List.of("-","3","LL3"))
                for(int lands:new int[]{2,6})
                for(int phase=0;phase<3;phase++){
                    var game=game();
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    var field=new ArrayList<Card>(pieces(p,others));
                    for(int i=0;i<lands;i++)field.add(LandReference.land(p,4));
                    for(Card c:field)c.setSickness(false);
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    p.getZone(ZoneType.Hand).setCards(pieces(p,hand));
                    p.setLife(life,null);
                    phase(game,p,q,phase);
                    var owner=mine==1?p:q;
                    var source=make(owner,"Name:Source","ManaCost:1","Types:Artifact",
                        "A:AB$ Mill | Cost$ 0 | Defined$ You | NumCards$ 2 | SpellDescription$ Mill.");
                    var list=new ArrayList<>(owner.getZone(ZoneType.Battlefield).getCards().stream().toList());
                    list.add(source);
                    owner.getZone(ZoneType.Battlefield).setCards(list);
                    var sa=ability(source,"Mill.");
                    var cost=new Cost(UNLESS[k],true);
                    var payers=new FCollection<Player>(several==1?List.of(p,q):List.of(p));
                    MyRandom.setRandom(new Random(7));
                    boolean will=SpellApiToAi.Converter.get(sa).willPayUnlessCost(p,sa,cost,false,payers);
                    boolean pay=will&&ComputerUtilCost.canPayCost(cost,sa,p,true);
                    out.printf("U %s %d %d %d %d %s %s %d %d %d %d%n",mode,mine,several,k,life,others,hand,lands,phase,will?1:0,pay?1:0);
                }
            }
            profile="Default";
            // checkApiLogic and preventRunAwayActivations consume MyRandom.
            for(int n:new int[]{0,1,2,5,9,10,11,15,20,30})for(int seed:new int[]{0,1,2,3,17,4000,123456,987654321}){
                var game=game();
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                phase(game,p,q,0);
                var host=make(p,"Name:Probe","ManaCost:2","Types:Creature Probe","PT:2/2",
                    "A:AB$ Pump | Cost$ 1 | Defined$ Self | NumAtt$ +1 | SpellDescription$ Pump.");
                p.getZone(ZoneType.Battlefield).setCards(List.of(host));
                var sa=ability(host,"Pump.");
                for(int i=0;i<n;i++)host.addAbilityActivated(sa);
                MyRandom.setRandom(new Random(seed));
                boolean play=gate.play(p,sa);
                out.printf("G %d %d %d %d%n",n,seed,play?1:0,MyRandom.getRandom().nextInt(100));
            }
            // AlwaysOnDiscard ignores a phase restriction at the AI's own end
            // step with more cards than its maximum hand size.
            gate.phases=false;
            for(int size:new int[]{6,7,8,9})for(int phase:new int[]{0,1,3})for(int n=0;n<2;n++){
                var game=game();
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                phase(game,p,q,phase);
                var host=make(p,"Name:Probe","ManaCost:2","Types:Creature Probe","PT:2/2",
                    "A:AB$ Pump | Cost$ 1 | Defined$ Self | NumAtt$ +1 | AILogic$ AlwaysOnDiscard | SpellDescription$ Pump.");
                p.getZone(ZoneType.Battlefield).setCards(List.of(host));
                p.getZone(ZoneType.Hand).setCards(pieces(p,"3".repeat(size)));
                var sa=ability(host,"Pump.");
                for(int i=0;i<n;i++)host.addAbilityActivated(sa);
                MyRandom.setRandom(new Random(7));
                boolean play=gate.play(p,sa);
                out.printf("A %d %d %d %d %d%n",size,phase,n,play?1:0,MyRandom.getRandom().nextInt(100));
            }
            gate.phases=true;
            // playReusable. Phases: own main 1, own main 2, opposing end
            // step, own end step, opposing declare attackers.
            var steps=List.of(PhaseType.MAIN1,PhaseType.MAIN2,PhaseType.END_OF_TURN,PhaseType.END_OF_TURN,PhaseType.COMBAT_DECLARE_ATTACKERS);
            for(int k=0;k<REUSE.length+2;k++)for(int phase=0;phase<steps.size();phase++){
                var game=game();
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                game.getPhaseHandler().devModeSet(steps.get(phase),phase==2||phase==4?q:p,false,7);
                Card host;
                if(k<REUSE.length){
                    host=make(p,"Name:Probe","ManaCost:2","Types:Creature Probe","PT:2/2",
                        "A:AB$ Pump | Cost$ "+REUSE[k]+" | Defined$ Self | NumAtt$ +1 | SpellDescription$ Pump.");
                }else{
                    host=make(p,"Name:Walker","ManaCost:3","Types:Planeswalker","Loyalty:3",
                        "A:AB$ Pump | Cost$ "+(k==REUSE.length?"AddCounter<1/LOYALTY>":"SubCounter<1/LOYALTY>")
                        +" | Planeswalker$ True | Defined$ Self | NumAtt$ +1 | SpellDescription$ Pump.");
                    host.setCounters(CounterEnumType.LOYALTY,3);
                }
                host.setCounters(CounterEnumType.P1P1,host.isCreature()?1:0);
                p.getZone(ZoneType.Battlefield).setCards(List.of(host));
                var sa=ability(host,"Pump.");
                out.printf("R %d %d %d%n",k,phase,Gate.reusable(p,sa)?1:0);
            }
            // doTriggerNoCost falls back to an opponent, an ally, then itself.
            for(String valid:List.of("Player","Opponent","You","Player.Other")){
                var game=game();
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                phase(game,p,q,0);
                var host=make(p,"Name:Probe","ManaCost:2","Types:Creature Probe","PT:2/2",
                    "A:AB$ Pump | Cost$ 0 | ValidTgts$ "+valid+" | TgtPrompt$ Choose | SpellDescription$ Pump.");
                p.getZone(ZoneType.Battlefield).setCards(List.of(host));
                var sa=ability(host,"Pump.");
                MyRandom.setRandom(new Random(7));
                boolean play=gate.trigger(p,sa);
                var chosen=sa.getTargets().getFirstTargetedPlayer();
                out.printf("T %s %d %d%n",valid,play?1:0,chosen==null?-1:game.getPlayers().indexOf(chosen));
            }
        }
    }
}
