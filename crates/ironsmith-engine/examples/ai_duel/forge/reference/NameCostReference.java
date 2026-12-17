// SPDX-License-Identifier: GPL-3.0-or-later
// Probe Forge's card-name exceptions around costs and payments:
// CountersRemoveAi's Dark Depths and Marit Lage checks for Vampire Hexmage
// (including a Thespian's Stage copy), ComputerUtil.getCardPreference's
// Reality Smasher discard, ComputerUtilMana.getAvailableManaSources'
// Pristine Talisman rider and chooseManaAbility's Cavern of Souls choice.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.ability.AbilityFactory;
import forge.game.card.*;
import forge.game.cost.Cost;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class NameCostReference extends ManaOrderReference {
    static Card token(Player owner){
        return script(owner,"tokenscripts/marit_lage.txt");
    }

    // A snow land with ice counters and no state trigger.
    static Card iceland(Player owner){
        return synth(owner,"Iceland","no cost","Snow Land");
    }

    static String code(List<Card> all,Card c){
        return c==null?"-":Integer.toString(all.indexOf(c));
    }

    public static void main(String[] args)throws Exception{
        res=args[0];
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        for(String t:List.of("Plains","Island","Swamp","Mountain","Forest"))CardType.Constant.BASIC_TYPES.add(t);
        CardType.Constant.CREATURE_TYPES.addAll(List.of("Elf","Probe","Avatar","Eldrazi","Human","Druid"));
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        try(var out=new PrintWriter(args[1])){
            for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                for(int seed=0;seed<4;seed++){
                    // D rows: Vampire Hexmage against Dark Depths. Kind 0 has no
                    // depths, 1 ours, 2 a Thespian's Stage copy of it, 3 the
                    // opponent's and 4 a snow land with ice counters only.
                    // Vampire Hexmage's own sacrifice is refused by
                    // checkSacrificeCost (its evaluation exceeds 150), so an
                    // artifact pays {1} for the same ability. Phase 0 is our
                    // second main phase, 1 the opponent's end step.
                    for(int kind=0;kind<5;kind++)for(int ice:new int[]{1,2,3,10})
                    for(int marit=0;marit<2;marit++)for(int walker=0;walker<2;walker++)
                    for(int phase=0;phase<2;phase++){
                        var game=game();
                        var p=game.getPlayers().get(0);
                        var q=game.getPlayers().get(1);
                        game.getPhaseHandler().devModeSet(phase==0?PhaseType.MAIN2:PhaseType.END_OF_TURN,phase==0?p:q,false,5);
                        var hexmage=synth(p,"Hexmage","1","Artifact",
                            "A:AB$ RemoveCounter | Cost$ 1 | ValidTgts$ Permanent | CounterType$ All | CounterNum$ All | SpellDescription$ Remove all counters from target permanent.");
                        var mine=new ArrayList<Card>(List.of(hexmage,source(p,'F')));
                        var theirs=new ArrayList<Card>();
                        Card depths=null;
                        if(kind==1||kind==3){
                            depths=card(kind==1?p:q,"dark_depths");
                        }else if(kind==2){
                            var original=card(p,"dark_depths");
                            depths=card(p,"thespians_stage");
                            var clone=depths.getSpellAbilities().stream().filter(a->a.getApi()==forge.game.ability.ApiType.Clone).findFirst().get();
                            clone.setActivatingPlayer(p);
                            depths.addCloneState(CardFactory.getCloneStates(original,depths,clone),game.getNextTimestamp());
                            depths.updateStateForView();
                        }else if(kind==4){
                            depths=iceland(p);
                        }
                        if(depths!=null){
                            depths.setCounters(CounterEnumType.ICE,ice);
                            (kind==3?theirs:mine).add(depths);
                        }
                        if(marit==1)mine.add(token(p));
                        if(walker==1){
                            var w=field(q,"W").get(0);
                            w.setCounters(CounterEnumType.LOYALTY,5);
                            theirs.add(w);
                        }
                        p.getZone(ZoneType.Battlefield).setCards(mine);
                        q.getZone(ZoneType.Battlefield).setCards(theirs);
                        var all=new ArrayList<Card>(mine);
                        all.addAll(theirs);
                        var sa=hexmage.getSpellAbilities().stream().filter(a->a.getApi()==forge.game.ability.ApiType.RemoveCounter).findFirst().get();
                        sa.setActivatingPlayer(p);
                        sa.resetTargets();
                        MyRandom.setRandom(new Random(seed));
                        boolean play=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
                        out.printf("D %s %d %d %d %d %d %d %s%n",mode,seed,kind,ice,marit,walker,phase,
                            play?code(all,sa.getTargets().getFirstTargetedCard()):"x");
                    }
                    // S rows: paying the unless discard of Reality Smasher's
                    // trigger (host 0) or of a plain creature (host 1).
                    for(int host=0;host<2;host++)
                    for(String held:List.of("L","1","5","L1","15","LL","51","L15","LL5","135","LLL"))
                    for(int lands:new int[]{0,2,7}){
                        var game=game();
                        var p=game.getPlayers().get(0);
                        var q=game.getPlayers().get(1);
                        game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,5);
                        var source=host==0?card(q,"reality_smasher"):CurveReference.card(q,5);
                        q.getZone(ZoneType.Battlefield).setCards(List.of(source));
                        var field=new ArrayList<Card>();
                        for(int i=0;i<lands;i++)field.add(source(p,'F'));
                        p.getZone(ZoneType.Battlefield).setCards(field);
                        var hand=new ArrayList<Card>();
                        for(char k:held.toCharArray())hand.add(k=='L'?source(p,'F'):CurveReference.card(p,k-'0'));
                        p.getZone(ZoneType.Hand).setCards(hand);
                        var sa=AbilityFactory.getAbility("DB$ Counter | Defined$ TriggeredSourceSA | UnlessCost$ Discard<1/Card> | UnlessPayer$ TriggeredSourceSAController",source);
                        sa.setActivatingPlayer(q);
                        MyRandom.setRandom(new Random(seed));
                        boolean pay=ComputerUtilCost.checkDiscardCost(p,new Cost("Discard<1/Card>",false),source,sa);
                        var chosen=((PlayerControllerAi)p.getController()).getAi().getCardsToDiscard(1,1,new CardCollection(hand),sa);
                        out.printf("S %s %d %d %s %d %d %s%n",mode,seed,host,held,lands,pay?1:0,
                            chosen==null||chosen.isEmpty()?"-":Integer.toString(hand.indexOf(chosen.getFirst())));
                    }
                    // T rows: Pristine Talisman (P) and Zhur-Taa Druid (Z)
                    // among basic lands.
                    for(int spell=0;spell<4;spell++)
                    for(String board:List.of("PF","FP","PFF","FPF","PI","IP","ZF","FZ","PZ","ZP","PFZ")){
                        var game=game();
                        var p=game.getPlayers().get(0);
                        game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,5);
                        var host=host(p,spell);
                        p.getZone(ZoneType.Hand).setCards(List.of(host));
                        var field=new ArrayList<Card>();
                        for(char k:board.toCharArray()){
                            var c=k=='P'?card(p,"pristine_talisman"):k=='Z'?card(p,"zhur_taa_druid"):source(p,k);
                            c.setSickness(false);
                            field.add(c);
                        }
                        p.getZone(ZoneType.Battlefield).setCards(field);
                        var sa=host.getFirstSpellAbility();
                        sa.setActivatingPlayer(p);
                        MyRandom.setRandom(new Random(seed));
                        out.printf("T %s %d %d %s %s%n",mode,seed,spell,board,pay(sa,p,field));
                    }
                    // C rows: Cavern of Souls naming Elf. Spell 0 is an Elf
                    // costing {1}{G}, 1 an Elf costing {2}, 2 a non-Elf
                    // costing {1}{G} and 3 a non-Elf costing {2}.
                    for(int spell=0;spell<4;spell++)
                    for(String board:List.of("CF","FC","CFF","FFC","CC","CI","IC","CCF")){
                        var game=game();
                        var p=game.getPlayers().get(0);
                        game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,5);
                        var host=synth(p,spell<2?"Elf":"Probe",spell%2==0?"1 G":"2",spell<2?"Creature Elf":"Creature Probe");
                        p.getZone(ZoneType.Hand).setCards(List.of(host));
                        var field=new ArrayList<Card>();
                        for(char k:board.toCharArray()){
                            Card c;
                            if(k=='C'){
                                c=card(p,"cavern_of_souls");
                                c.setChosenType("Elf");
                            }else c=source(p,k);
                            c.setSickness(false);
                            field.add(c);
                        }
                        p.getZone(ZoneType.Battlefield).setCards(field);
                        var sa=host.getFirstSpellAbility();
                        sa.setActivatingPlayer(p);
                        MyRandom.setRandom(new Random(seed));
                        String paid=pay(sa,p,field);
                        int uncounterable=0;
                        for(var m:sa.getPayingMana())if(m.addsNoCounterMagic(sa))uncounterable++;
                        out.printf("C %s %d %d %s %s %d%n",mode,seed,spell,board,paid,uncounterable);
                    }
                }
            }
        }
    }
}
