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

public class TypeReference extends Reference {
    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        try(var out=new PrintWriter(args[1])){
            var basics=List.of("Plains","Island","Swamp","Mountain","Forest");
            CardType.Constant.BASIC_TYPES.addAll(basics);
            CardType.Constant.LAND_TYPES.addAll(basics);
            var kinds=List.of("Artifact","Creature","Enchantment","Instant","Sorcery");
            var all=List.of("Artifact","Creature","Enchantment","Instant","Sorcery","Planeswalker","Land");
            var entries=List.of(registered("A"),registered("B"));
            var rules=new GameRules(GameType.Constructed);
            var game=new Game(entries,rules,new Match(rules,entries,"Types"));
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            var source=fixture(p,false,0,0,"");
            var key=Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of("Name:Reducer","ManaCost:3","Types:Artifact",
                "S:Mode$ ReduceCost | ValidCard$ Card.ChosenType | Type$ Spell | Activator$ You | Amount$ 1 | Description$ Reduction.",
                "Oracle:Reduction.")),"TST",CardRarity.Common),p);
            var rng=new Random(47);
            var labels=List.of("Artifact","Creature","Enchantment","Instant","Sorcery","Planeswalker",
                    "Land Plains","Land Island","Land Swamp","Land Mountain","Land Forest","Artifact Creature");
            for(int state=0;state<1024;state++){
                var lists=new ArrayList<String>();
                for(int group=0;group<5;group++){
                    var zone=List.of(ZoneType.Battlefield,ZoneType.Hand,ZoneType.Graveyard,ZoneType.Library,ZoneType.Battlefield).get(group);
                    var owner=group==4?q:p;
                    var pattern=new StringBuilder("-");
                    var cards=new ArrayList<Card>();
                    int n=rng.nextInt(10);
                    for(int i=0;i<n;i++){
                        int k=rng.nextInt(labels.size());
                        if(zone==ZoneType.Battlefield && (k==3||k==4))k=11;
                        var c=fixture(owner,false,2,2,"");
                        c.setType(CardType.parse(labels.get(k),false));
                        pattern.append(Integer.toHexString(k));
                        cards.add(c);
                    }
                    owner.getZone(zone).setCards(cards);
                    if(group==0)for(var c:cards)c.setTapped(true);
                    lists.add(pattern.toString());
                }
                out.printf("%d %s",state,String.join(" ",lists));
                for(int test=0;test<7;test++){
                    var type=test<4?"Card":test==5?"Land":"Basic Land";
                    String logic=switch(test){
                        case 2->"ProtectionFromType";
                        case 4->"MostNeededType";
                        case 5->"ChosenLandwalk";
                        default->"";
                    };
                    var valid=switch(test){
                        case 0->List.of("Artifact","Creature","Land");
                        case 1->kinds;
                        case 2,3->all;
                        default->basics;
                    };
                    game.getPhaseHandler().devModeSet(test==0?PhaseType.UNTAP:PhaseType.MAIN1,p,false,8);
                    var sa=AbilityFactory.getAbility("SP$ ChooseType | Type$ "+type+" | Defined$ You | Cost$ 1"+(logic.isEmpty()?"":" | AILogic$ "+logic),test==1?key:source);
                    sa.setActivatingPlayer(p);
                    MyRandom.setRandom(new Random(state));
                    var choice=p.getController().chooseSomeType(type,sa,valid,false);
                    if(!valid.contains(choice))throw new AssertionError(choice);
                    out.print(" "+valid.indexOf(choice));
                }
                out.println();
            }
        }
    }
}
