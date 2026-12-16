// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.game.ability.AbilityFactory;
import forge.game.spellability.SpellAbility;
import forge.game.ability.effects.SkipPhaseEffect;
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

public class GenericReference extends ControlReference {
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

            for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Generic"));
                game.setAge(GameStage.Play);
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,6);
                var host=CurveReference.card(p,3);
                for(String mine:List.of("-","1","12","5"))
                for(String theirs:List.of("-","2","4","41","135","25"))
                for(int life:new int[]{2,5,7,9,15,20})
                for(int seed:new int[]{5,7,8,111}){
                    field(p,mine);
                    field(q,theirs);
                    p.setLife(life,null);
                    out.printf("F %s %s %s %d %d ",mode,mine,theirs,life,seed);
                    choose(out,host,p,"FoodOrTreasure",seed,"Food","Treasure");
                }
                if(!mode.equals("Default"))continue;
                field(q,"-");
                for(String known:List.of("-","L","4","345A","LLLLL","12345","135AB","5A3H1LL","LLLL454AB"))
                for(int life=1;life<25;life++){
                    var revealed=field(p,known);
                    p.getZone(ZoneType.Battlefield).setCards(revealed.stream().filter(c->c.isCreature()).toList());
                    p.getZone(ZoneType.Exile).setCards(revealed.stream().filter(c->c.isLand()).toList());
                    p.getZone(ZoneType.Graveyard).setCards(revealed.stream().filter(c->c.isArtifact()).toList());
                    q.setLife(life,null);
                    out.printf("G %s %d ",known,life);
                    choose(out,host,q,"CombustibleGearhulk",7,"Draw","Damage");
                }
                for(String card:List.of("L","1","3","5","A","H"))
                for(int life=1;life<=24;life++)
                for(int seed:new int[]{5,6,7,4000,5000}){
                    var top=field(p,card);
                    field(p,"-");
                    p.getZone(ZoneType.Library).setCards(top);
                    host.clearImprintedCards();
                    host.addImprintedCard(top.get(0));
                    q.setLife(life,null);
                    out.printf("P %s %d %d ",card,life,seed);
                    choose(out,host,q,"SinProdder",seed,"Yes","No");
                }
                for(int seed=1;seed<=24;seed++){
                    out.printf("T %d ",seed);
                    choose(out,host,q,"Phasing",seed,"Creature","Artifact","Land","Enchantment");
                }
                var sa=AbilityFactory.getAbility("DB$ Draw | SpellDescription$ Draw.",host);
                sa.setActivatingPlayer(p);
                for(int skip=0;skip<4;skip++){
                    q.getZone(ZoneType.Command).setCards(List.of());
                    if((skip&1)>0)SkipPhaseEffect.createSkipPhaseEffect(sa,q,null,null,"Draw");
                    if((skip&2)>0)SkipPhaseEffect.createSkipPhaseEffect(sa,q,null,"BeginCombat",null);
                    for(int seed=1;seed<=24;seed++){
                        out.printf("S %d %d ",skip,seed);
                        choose(out,host,q,"Fatespinner",seed,"Draw step","Main phase","Combat phase");
                    }
                }
            }
        }
    }

    static void choose(PrintWriter out,Card host,Player player,String logic,int seed,String... labels) {
        var sa=AbilityFactory.getAbility("DB$ GenericChoice | AILogic$ "+logic+" | SpellDescription$ Choose.",host);
        sa.setActivatingPlayer(host.getOwner());
        var choices=new ArrayList<SpellAbility>();
        for(String name:labels){
            var choice=AbilityFactory.getAbility("DB$ Draw | SpellDescription$ "+name,host);
            if(!choice.getDescription().equals(name))throw new AssertionError(choice.getDescription());
            choices.add(choice);
        }
        MyRandom.setRandom(new Random(seed));
        var chosen=new forge.ai.ability.ChooseGenericAi().chooseSingleSpellAbility(player,sa,choices,Map.of());
        out.printf("%d %d%n",choices.indexOf(chosen),MyRandom.getRandom().nextInt(100));
    }
}
