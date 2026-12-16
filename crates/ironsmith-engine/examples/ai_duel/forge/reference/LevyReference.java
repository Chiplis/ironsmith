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

public class LevyReference extends DemandReference {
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

            for(String mode:List.of("Default","Experimental")){
                profile=mode;
                int n=2;
                var entries=List.of(registered("A"),registered("B"),registered("C"),registered("D")).subList(0,n);
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Demand"));
                game.setAge(GameStage.Play);
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,6);
                var sa=spell(p);
                sa.getAdditionalAbility("RepeatSubAbility").setActivatingPlayer(p);
                for(String board:List.of("-","L","B","31","A1","B12","L2B","5E3","W1A","3A1B"))
                for(String hand:List.of("-","L","13","31L","5A1B","LLLL3215","322154BLL"))
                for(int life:new int[]{4,6,10,20})
                for(int x:new int[]{1,2,4}){
                    q.getZone(ZoneType.Graveyard).setCards(List.of());
                    var held=field(q,hand);
                    var field=field(q,board);
                    q.getZone(ZoneType.Hand).setCards(held);
                    q.setLife(life,null);
                    MyRandom.setRandom(new Random(7));
                    sa.setXManaCostPaid(x);
                    new forge.game.ability.effects.RepeatEffect().resolve(sa);
                    var left=q.getCardsIn(ZoneType.Battlefield);
                    var kept=q.getCardsIn(ZoneType.Hand);
                    if(life-q.getLife()+(field.size()-left.size()+held.size()-kept.size())*3!=3*x)
                        throw new AssertionError(board+" "+hand+" "+life+" "+x);
                    out.printf("%s %s %s %d %d %d %d %d %d%n",mode,board,hand,life,x,
                        mask(field,left),mask(held,kept),q.getLife(),MyRandom.getRandom().nextInt(100));
                    AiCardMemory.clearMemorySet(q,AiCardMemory.MemorySet.PAYS_SAC_COST);
                }
            }
        }
    }
    static int mask(List<Card> source,forge.game.card.CardCollectionView kept){
        int mask=0;
        for(int i=0;i<source.size();i++)if(kept.contains(source.get(i)))mask|=1<<i;
        return mask;
    }
}
