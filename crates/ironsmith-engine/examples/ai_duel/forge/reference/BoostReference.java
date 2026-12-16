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

public class BoostReference extends Reference {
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
            String[] boosts={"Pump | NumAtt$ +1 | NumDef$ +1","Pump | NumAtt$ +2 | NumDef$ +0","Pump | NumAtt$ -1 | NumDef$ +3",
                "PutCounter | CounterType$ P1P1 | CounterNum$ 2","PutCounter | CounterType$ P1P1 | CounterNum$ 1"};
            for(int type=0;type<boosts.length;type++)for(int cost=0;cost<4;cost++)for(int timing=0;timing<2;timing++){
                String payment=new String[]{"2","1 G","R","T"}[cost];
                String ab="A:AB$ "+boosts[type]+" | Defined$ Self | Cost$ "+payment+(timing==1?" | SorcerySpeed$ True":"")+" | SpellDescription$ Boost";
                var cardRules=CardRules.fromScript(List.of("Name:Unit","ManaCost:3","Types:Creature","PT:2/2",ab,"Oracle:Boost."));
                for(int state=0;state<3;state++)for(int mana=0;mana<4;mana++){
                    var entries=List.of(registered("A"),registered("B"));
                    var rules=new GameRules(GameType.Constructed);
                    var game=new Game(entries,rules,new Match(rules,entries,"Boost"));
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,7);
                    var unit=Card.fromPaperCard(new PaperCard(cardRules,"TST",CardRarity.Common),p);
                    var field=new ArrayList<Card>();
                    field.add(unit);
                    for(int i=0;i<mana;i++)field.add(LandReference.land(p,4));
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    unit.setSickness(state==1);
                    unit.setTapped(state==2);
                    for(var a:unit.getSpellAbilities())a.setActivatingPlayer(p);
                    var other=fixture(q,false,3,3,"");
                    other.setSickness(false);
                    q.getZone(ZoneType.Battlefield).setCards(List.of(other));
                    MyRandom.setRandom(new Random(7));
                    out.printf("%d %d %d %d %d %d %d %d %d%n",type,cost,timing,state,mana,
                        ComputerUtilCombat.predictPowerBonusOfAttacker(unit,other,null,false),
                        ComputerUtilCombat.predictToughnessBonusOfAttacker(unit,other,null,false),
                        ComputerUtilCombat.predictPowerBonusOfBlocker(other,unit,false),
                        ComputerUtilCombat.predictToughnessBonusOfBlocker(other,unit,false));
                }
            }
        }
    }
}
