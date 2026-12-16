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

public class SeatReference extends Reference {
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
                for(int state=0;state<48;state++){
                    for(int i=0;i<size;i++){
                        var owner=game.getPlayers().get(i);
                        var field=new ArrayList<Card>();
                        int n=(state/(i%3+1)+i)%4;
                        for(int j=0;j<n;j++){
                            int power=1+(i+j+state)%5;
                            var c=fixture(owner,false,power,3,j==1?"Flying":"");
                            c.setManaCost(forge.card.mana.ManaCost.get((state+j+i)%6));
                            field.add(c);
                        }
                        var rock=fixture(owner,false,0,0,"");
                        rock.setType(CardType.parse("Artifact",false));
                        rock.setManaCost(forge.card.mana.ManaCost.get((state*i)%7));
                        field.add(rock);
                        owner.getZone(ZoneType.Battlefield).setCards(field);
                        var hand=new ArrayList<Card>();
                        for(int j=0;j<(state%5);j++){
                            var c=fixture(owner,false,2,2,"");
                            c.setManaCost(forge.card.mana.ManaCost.get((state+i+j)%7));
                            hand.add(c);
                        }
                        owner.getZone(ZoneType.Hand).setCards(hand);
                    }
                    for(int seat=0;seat<size;seat++){
                        var p=game.getPlayers().get(seat);
                        game.getPhaseHandler().devModeSet(PhaseType.MAIN2,p,false,8);
                        var source=fixture(p,false,0,0,"");
                        source.setType(CardType.parse("Sorcery",false));
                        var brain=((PlayerControllerAi)p.getController()).getAi();
                        for(int seed:List.of(7,4096)){
                            int mask=0, willing=0;
                            int i=0;
                            for(String logic:List.of("GainControl","Aminatou","","CMCInHand","CMCOppControlsByPower","")){
                                var sa=AbilityFactory.getAbility("SP$ "+(i<3?"ChooseDirection":"ChooseEvenOdd")+" | Cost$ 1"+(logic.isEmpty()?"":" | AILogic$ "+logic),source);
                                sa.setActivatingPlayer(p);
                                MyRandom.setRandom(new Random(seed));
                                if(i<3?brain.chooseDirection(sa):brain.chooseEvenOdd(sa))mask|=1<<i;
                                if(SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay())willing|=1<<i;
                                i++;
                            }
                            out.printf("%d %d %d %d %d %d%n",size,state,seat,seed,mask,willing);
                        }
                    }
                }
            }
        }
    }
}
