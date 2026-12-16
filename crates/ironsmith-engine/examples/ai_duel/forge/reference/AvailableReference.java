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

public class AvailableReference extends Reference {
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

            CardType.Constant.BASIC_TYPES.add("Island");
            for(int floating=0;floating<=3;floating++){
                var entries=List.of(registered("P"),registered("Q"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Estimate"));
                var p=game.getPlayers().get(0);
                game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,7);
                var island=LandReference.land(p,1);
                for(int j=0;j<floating;j++)p.getManaPool().addMana(new forge.game.mana.Mana(MagicColor.BLUE,island,null,p));
                for(int n=0;n<=3;n++)for(int kind=0;kind<=3;kind++)for(int fast=0;fast<4;fast++){
                    var board=new ArrayList<Card>();
                    var spec=CardRules.fromScript(List.of("Name:Battery"+kind,"ManaCost:3","Types:Artifact",
                        "A:AB$ Mana | Cost$ "+(kind==0?"":kind+" ")+"T | Produced$ C | Amount$ 3 | SpellDescription$ Add {C}{C}{C}.","Oracle:Battery."));
                    for(int j=0;j<n;j++)board.add(Card.fromPaperCard(new PaperCard(spec,"TST",CardRarity.Common),p));
                    if(fast>0)board.add(MixedLandReference.make(p,fast==1?0:fast==2?2:8));
                    p.getZone(ZoneType.Battlefield).setCards(board);
                    for(int mask=0;mask<(1<<board.size());mask++){
                        for(int i=0;i<board.size();i++)board.get(i).setTapped(((mask>>i)&1)==1);
                        out.printf("%d %d %d %d %d %d%n",floating,n,kind,fast,mask,ComputerUtilMana.getAvailableManaEstimate(p,true));
                    }
                }
            }
        }
    }
}
