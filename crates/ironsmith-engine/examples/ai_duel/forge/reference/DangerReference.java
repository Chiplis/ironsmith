// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.card.CardType;
import forge.game.*;
import forge.game.ability.AbilityFactory;
import forge.game.phase.PhaseType;
import forge.game.zone.ZoneType;
import forge.util.*;
import java.io.PrintWriter;
import java.util.List;

public class DangerReference extends Reference {
    public static void main(String[] args)throws Exception {
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        try(var out=new PrintWriter(args[1])){
            String[] spells={"Destroy","DealDamage | NumDmg$ 3","ChangeZone | Origin$ Battlefield | Destination$ Exile",
                "ChangeZone | Origin$ Battlefield | Destination$ Hand","GainControl","Tap","Pump | NumAtt$ -3 | NumDef$ -3 | IsCurse$ True",
                "Pump | NumAtt$ 3 | NumDef$ 3","PutCounter | CounterType$ M1M1 | CounterNum$ 3 | IsCurse$ True"};
            for(String name:List.of("Default","Cautious","Reckless","Experimental")){
                profile=name;
                for(int action=0;action<spells.length;action++)for(int n:new int[]{1,3,4})
                for(int k=0;k<3;k++)for(int seat=0;seat<2;seat++)for(int counter=0;counter<2;counter++){
                    var entries=List.of(registered("A"),registered("B"));
                    var rules=new GameRules(GameType.Constructed);
                    var game=new Game(entries,rules,new Match(rules,entries,"Danger"));
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    var caster=game.getPlayers().get(seat);
                    game.getPhaseHandler().devModeSet(PhaseType.MAIN2,q,false,5);
                    var creature=fixture(p,false,n,n,k==1?"Indestructible":"");
                    p.getZone(ZoneType.Battlefield).setCards(List.of(creature));
                    if(k==2)creature.setCounters(forge.game.card.CounterEnumType.SHIELD,1);
                    var card=fixture(caster,false,0,0,"");
                    card.setType(CardType.parse("Instant",false));
                    var sa=AbilityFactory.getAbility("SP$ "+spells[action]+" | ValidTgts$ Creature | Cost$ 1 | SpellDescription$ Cast.",card);
                    sa.setActivatingPlayer(caster);
                    sa.getTargets().add(creature);
                    MyRandom.setRandom(new java.util.Random(7));
                    game.getStack().add(sa);
                    if(counter==1){
                        var source=fixture(p,false,0,0,"");
                        source.setType(CardType.parse("Instant",false));
                        var permission=AbilityFactory.getAbility("SP$ Counter | ValidTgts$ Spell | Cost$ U | SpellDescription$ Counter",source);
                        permission.setActivatingPlayer(p);
                        permission.getTargets().add(game.getStack().peekAbility());
                        game.getStack().add(permission);
                    }
                    boolean threat=ComputerUtil.predictThreatenedObjects(p,null).contains(creature);
                    boolean dead=ComputerUtil.predictCreatureWillDieThisTurn(p,creature,null);
                    var probe=fixture(p,false,0,0,"");
                    probe.setType(CardType.parse("Instant",false));
                    var remove=AbilityFactory.getAbility("SP$ Destroy | ValidTgts$ Creature | Cost$ B | SpellDescription$ Destroy.",probe);
                    remove.setActivatingPlayer(p);
                    var blink=AbilityFactory.getAbility("SP$ ChangeZone | ValidTgts$ Creature.YouCtrl | Origin$ Battlefield | Destination$ Exile | Cost$ W | SpellDescription$ Save.",probe);
                    blink.setActivatingPlayer(p);
                    boolean redundant=ComputerUtil.predictCreatureWillDieThisTurn(p,creature,remove);
                    boolean save=ComputerUtil.predictThreatenedObjects(p,blink).contains(creature);
                    out.printf("%s %d %d %d %d %d %d %d %d %d%n",name,action,n,k,seat,counter,threat?1:0,dead?1:0,redundant?1:0,save?1:0);
                }
            }
        }
    }
}
