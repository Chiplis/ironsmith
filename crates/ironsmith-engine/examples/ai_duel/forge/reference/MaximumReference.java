// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.ai.simulation.*;
import forge.ai.simulation.GameStateEvaluator.Score;
import forge.game.ability.AbilityFactory;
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

public class MaximumReference extends Reference {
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
            var game=new Game(entries,rules,new Match(rules,entries,"Modes"));
            var p=game.getPlayers().get(0);
            game.getPhaseHandler().devModeSet(PhaseType.MAIN2,p,false,8);
            var source=fixture(p,false,0,0,"");
            source.setType(CardType.parse("Sorcery",false));
            p.getZone(ZoneType.Hand).setCards(List.of(source));
            for(int amount=1;amount<=8;amount++){
                var field=new ArrayList<Card>();
                for(int i=0;i<amount;i++)field.add(LandReference.land(p,4));
                p.getZone(ZoneType.Battlefield).setCards(field);
                for(String price:List.of("X","X G","X X","X X 1 G","X 2 G","X G G")){
                    var sa=AbilityFactory.getAbility("SP$ Draw | Cost$ "+price+" | NumCards$ X | SpellDescription$ Draw X cards.",source);
                    sa.setActivatingPlayer(p);
                    var sim=new SimulationController(new Score(0));
                    var picker=new SpellAbilityChoicesIterator(sim);
                    sim.evaluateSpellAbility(List.of(sa),0);
                    picker.announceX(sa);
                    out.printf("%d %s %d%n",amount,price.replace(" ",""),sa.getXManaCostPaid());
                    AiCardMemory.clearMemorySet(p,AiCardMemory.MemorySet.PAYS_TAP_COST);
                }
            }
        }
    }
}
