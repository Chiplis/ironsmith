// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.combat.Combat;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;
import forge.game.card.CounterEnumType;
import forge.game.ability.AbilityFactory;

public class CounterTargetReference extends Reference {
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
        try(var out=new PrintWriter(args[1])){

            var rng=new Random(4481);
            var entries=List.of(registered("A"),registered("B"));
            var rules=new GameRules(GameType.Constructed);
            var game=new Game(entries,rules,new Match(rules,entries,"Counters"));
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            var source=fixture(p,false,0,0,"");
            source.setType(CardType.parse("Sorcery",false));
            source.setManaCost(forge.card.mana.ManaCost.get(1));
            p.getZone(ZoneType.Hand).setCards(List.of(source));
            var counters=List.of(CounterEnumType.P1P1,CounterEnumType.CHARGE,CounterEnumType.M1M1,CounterEnumType.AGE);
            for(int state=0;state<640;state++){
                var all=new ArrayList<Card>();
                out.print(state);
                for(var owner:List.of(p,q)){
                    var field=new ArrayList<Card>();
                    for(int i=0;i<3;i++){
                        int power=2+i;
                        var card=fixture(owner,false,power,power+3,"");
                        field.add(card);
                        all.add(card);
                        out.print(" ");
                        for(var k:counters){
                            int amount=rng.nextInt(3)==0?rng.nextInt(4)+1:0;
                            out.print(amount);
                            if(amount>0)card.setCounters(k,amount);
                        }
                    }
                    owner.getZone(ZoneType.Battlefield).setCards(field);
                }
                for(var phase:List.of(PhaseType.MAIN1,PhaseType.MAIN2)){
                    game.getPhaseHandler().devModeSet(phase,p,false,5);
                    for(var choice:List.of("MultiplyCounter | CounterType$ P1P1","MultiplyCounter | CounterType$ M1M1",
                        "MultiplyCounter | CounterType$ CHARGE","MultiplyCounter","AddOrRemoveCounter","RemoveCounter | CounterType$ All | CounterNum$ All")){
                        var sa=AbilityFactory.getAbility("SP$ "+choice+" | Cost$ 1 | ValidTgts$ Creature | SpellDescription$ Probe",source);
                        sa.setActivatingPlayer(p);
                        MyRandom.setRandom(new Random(state));
                        var decision=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                        out.print(" "+(decision.willingToPlay()?all.indexOf(sa.getTargets().getFirstTargetedCard()):-1));
                    }
                }
                out.println();
            }
        }
    }
}
