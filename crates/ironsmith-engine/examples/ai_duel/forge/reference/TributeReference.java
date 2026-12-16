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

public class TributeReference extends Reference {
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
                var game=new Game(entries,rules,new Match(rules,entries,"Sacrifice"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                var source=fixture(p,false,1,2,"");
                source.setName("Rider");
                var altar=fixture(p,false,0,0,"");
                altar.setType(CardType.parse("Sorcery",false));
                var cost=forge.game.ability.AbilityFactory.getAbility("SP$ Draw | Cost$ 1 Sac<1/Permanent> | NumCards$ 2 | SpellDescription$ Test",altar);
                cost.setActivatingPlayer(p);
                p.getZone(ZoneType.Hand).setCards(List.of(altar));
                var exile=forge.game.ability.AbilityFactory.getAbility("DB$ ChangeZone | Origin$ Battlefield,Graveyard | Destination$ Exile | ValidTgts$ Creature.Other | TargetMin$ 0 | TargetMax$ 1 | TgtZone$ Battlefield,Graveyard | AILogic$ SaviorOfOllenbock",source);
                exile.setActivatingPlayer(p);
                game.getPhaseHandler().devModeSet(PhaseType.MAIN2,p,false,8);
                for(int own=0;own<=6;own++)for(int other=0;other<=5;other++){
                    List<Card> theirExile=List.of();
                    if(other>0){
                        var enemy=fixture(q,false,other,other,"");
                        enemy.setExiledWith(source);
                        theirExile=List.of(enemy);
                    }
                    q.getZone(ZoneType.Exile).setCards(theirExile);
                    source.removeSVar("SacMe");
                    p.getZone(ZoneType.Battlefield).setCards(List.of(source));
                    if(own>0){
                        var future=fixture(p,false,own,own,"");
                        p.getZone(ZoneType.Graveyard).setCards(List.of(future));
                        exile.resetTargets();
                        SpecialCardAi.SaviorOfOllenbock.consider(p,exile);
                        if(!exile.getTargets().contains(future))throw new AssertionError();
                    }
                    for(String kinds:List.of("1","2","12","21","A1","1A","3B","B2","A3B","21B","2C1","BA2","CA3","13C","23","31","12A3","ABC")){
                        var board=new ArrayList<Card>();
                        board.add(source);
                        for(char ch:kinds.toCharArray()){
                            boolean art=Character.isLetter(ch);
                            int n=art?ch-'A':ch-'0';
                            var c=fixture(p,false,n,n,"");
                            if(art)c.setType(CardType.parse("Artifact",false));
                            c.setManaCost(forge.card.mana.ManaCost.get(n));
                            board.add(c);
                        }
                        p.getZone(ZoneType.Battlefield).setCards(board);
                        MyRandom.setRandom(new Random(7));
                        var best=ComputerUtil.chooseSacrificeType(p,"Permanent",cost,null,false,2,null);
                        if(best==null||best.size()!=2)throw new AssertionError();
                        out.printf("%s %d %d %s %d %d %d%n",mode,own,other,kinds,source.hasSVar("SacMe")?1:0,board.indexOf(best.get(0)),board.indexOf(best.get(1)));
                    }
                }
            }
        }
    }
}
