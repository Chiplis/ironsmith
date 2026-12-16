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
import forge.game.ability.AbilityFactory;
import forge.game.card.CounterType;
import forge.game.card.CounterEnumType;
import forge.game.player.PlayerController.BinaryChoiceType;

public class CounterKindReference extends Reference {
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

            var entries=List.of(registered("A"),registered("B"));
            var rules=new GameRules(GameType.Constructed);
            var game=new Game(entries,rules,new Match(rules,entries,"Counter types"));
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            var ai=p.getController();
            var source=fixture(p,false,2,2,"");
            var put=AbilityFactory.getAbility("SP$ PutCounter | Cost$ 1 | Defined$ Self | CounterType$ Any",source);
            var change=AbilityFactory.getAbility("SP$ AddOrRemoveCounter | Cost$ 1 | Defined$ Self",source);
            var remove=AbilityFactory.getAbility("SP$ RemoveCounter | Cost$ 1 | Defined$ Self | CounterType$ Any",source);
            for(var sa:List.of(put,change,remove))sa.setActivatingPlayer(p);
            var rng=new Random(31);
            var pool=List.<CounterType>of(CounterEnumType.P1P1,CounterEnumType.M1M1,CounterEnumType.AGE,
                CounterEnumType.LOYALTY,CounterEnumType.ICE,CounterEnumType.BLAZE,CounterEnumType.TIME,
                CounterEnumType.CHARGE,CounterEnumType.AWAKENING,CounterEnumType.WAGE,CounterEnumType.STUN,
                CounterEnumType.GHOSTFORM,CounterEnumType.FINALITY,CounterEnumType.TRAINING,CounterEnumType.MANIFESTATION);
            for(var owner:List.of(p,q)) for(int kind=0;kind<=9;kind++){
                var c=fixture(owner,kind==4||kind==5,2,kind==3?0:2,
                        switch(kind){case 1->"Undying";case 2->"Persist";default->"";});
                if(kind==5)c.setName("Dark Depths");
                if(kind==6){c.setName("Iceberg");c.setType(CardType.parse("Enchantment",false));}
                if(kind==7)c.setName("Chronozoa");
                if(kind==8)c.setType(CardType.parse("Planeswalker",false));
                owner.getZone(ZoneType.Battlefield).setCards(List.of(c));
                var choices=kind==9?List.<CounterType>of(CounterEnumType.POISON,CounterEnumType.ENERGY,CounterEnumType.EXPERIENCE):pool;
                var params=new HashMap<String,Object>();
                params.put("Target",kind==9?owner:c);
                for(int i=0;i<128;i++){
                    var menu=new ArrayList<>(choices);
                    Collections.shuffle(menu,rng);
                    menu=new ArrayList<>(menu.subList(0,1+rng.nextInt(menu.size())));
                    if(kind==8&&!menu.contains(CounterEnumType.LOYALTY))menu.add(CounterEnumType.LOYALTY);
                    out.printf("%d %d ",owner==p?0:1,kind);
                    for(var t:menu)out.print(Integer.toHexString(choices.indexOf(t)));
                    out.printf(" %d %d",menu.indexOf(ai.chooseCounterType(menu,put,"",params)),
                            menu.indexOf(ai.chooseCounterType(menu,remove,"",params)));
                    if(kind!=9){
                        out.print(" "+menu.indexOf(ai.chooseCounterType(menu,change,"",params))+" ");
                        for(var t:menu){
                            params.put("CounterType",t);
                            out.print(ai.chooseBinary(change,"",BinaryChoiceType.AddOrRemove,params)?"1":"0");
                        }
                    }
                    out.println();
                }
            }
        }
    }
}
