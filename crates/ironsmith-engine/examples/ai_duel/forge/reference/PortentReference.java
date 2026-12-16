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

public class PortentReference extends Reference {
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
            for(int size=2;size<=6;size++){
                var entries=new ArrayList<forge.game.player.RegisteredPlayer>();
                for(int i=0;i<size;i++)entries.add(registered("P"+i));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Seats"));
                var p=game.getPlayers().get(0);
                for(int active=0;active<size;active++)for(boolean end:List.of(false,true)){
                    var turn=game.getPlayers().get(active);
                    game.getPhaseHandler().devModeSet(end?PhaseType.END_OF_TURN:PhaseType.MAIN2,turn,false,6);
                    for(int weakest=1;weakest<size;weakest++){
                        int i=0;
                        for(var player:game.getPlayers())player.setLife(i++==weakest?5:20,null);
                        for(int kind=0;kind<=4;kind++){
                            var source=fixture(p,false,0,0,"");
                            source.setType(CardType.parse(kind==0?"Sorcery":"Artifact",false));
                            source.setManaCost(forge.card.mana.ManaCost.get(1));
                            p.getZone(kind==0?ZoneType.Hand:ZoneType.Battlefield).setCards(List.of(source));
                            String cost=List.of("1","1","T","0","1 | SorcerySpeed$ True").get(kind);
                            for(int target=0;target<=2;target++){
                                String valid=List.of("Defined$ You","ValidTgts$ Player","ValidTgts$ Opponent").get(target);
                                var sa=AbilityFactory.getAbility((kind==0?"SP":"AB")+"$ RearrangeTopOfLibrary | Cost$ "+cost+" | "+valid+" | NumCards$ 3 | MayShuffle$ True",source);
                                sa.setActivatingPlayer(p);
                                for(int seed:List.of(1,7,89,179)){
                                    MyRandom.setRandom(new Random(seed));
                                    var decision=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                                    var chosen=sa.getTargets().getFirstTargetedPlayer();
                                    out.printf("%d %d %d %d %d %d %d %d%n",size,active,end?1:0,weakest,kind,target,seed,!decision.willingToPlay()?-2:chosen==null?-1:game.getPlayers().indexOf(chosen));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
