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

public class ReserveReference extends Reference {
    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ARTIFACT_TYPES.add("Equipment");
        CardType.Constant.BASIC_TYPES.add("Forest");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        try(var out=new PrintWriter(args[1])){

            for(int equipCost=1;equipCost<=3;equipCost++)for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Reserve"));
                var p=game.getPlayers().get(0);
                var ph=game.getPhaseHandler();
                var held=AiCardMemory.MemorySet.HELD_MANA_SOURCES_FOR_MAIN2;
                for(int size:new int[]{3,4,6})for(int mana=equipCost;mana<=6;mana++){
                    var equip=Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of(
                        "Name:Blade","ManaCost:1","Types:Artifact Equipment","K:Equip:"+equipCost,
                        "S:Mode$ Continuous | Affected$ Creature.EquippedBy | AddPower$ 1 | AddToughness$ 1 | Description$ Equipped creature gets +1/+1.","Oracle:Equip.")),
                        "TST",CardRarity.Common),p);
                    var small=CurveReference.card(p,1);
                    var big=CurveReference.card(p,size);
                    var field=new ArrayList<>(List.of(equip,small,big));
                    for(int i=0;i<mana;i++)field.add(LandReference.land(p,4));
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    var sa=equip.getSpellAbilities().stream().filter(z->z.getApi()==forge.game.ability.ApiType.Attach).findFirst().orElseThrow();
                    sa.setActivatingPlayer(p);
                    equip.attachToEntity(small,sa);
                    game.getAction().checkStaticAbilities();
                    for(String hand:List.of("-","1","2","3","4","5","14","32","52","245","421")){
                        p.getZone(ZoneType.Hand).setCards(FightReference.army(p,hand));
                        ph.devModeSet(PhaseType.MAIN1,p,false,7);
                        AiCardMemory.clearMemorySet(p,held);
                        AiCardMemory.clearMemorySet(p,AiCardMemory.MemorySet.ATTACHED_THIS_TURN);
                        MyRandom.setRandom(new Random(7));
                        sa.resetTargets();
                        boolean want=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
                        int n=AiCardMemory.isMemorySetEmpty(p,held)?0:AiCardMemory.getMemorySet(p,held).size();
                        boolean early=want&&ComputerUtilCost.canPayCost(sa,p,false);
                        ph.devModeSet(PhaseType.MAIN2,p,false,7);
                        boolean later=want&&ComputerUtilCost.canPayCost(sa,p,false);
                        out.printf("%s %d %d %s %d %d %d %d %d%n",mode,size,mana,hand,n,want?1:0,early?1:0,later?1:0,equipCost);
                    }
                    equip.unattachFromEntity(small);
                }
            }
        }
    }
}
