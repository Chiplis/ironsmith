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

public class TribeReference extends Reference {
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
            var types=List.of("Elf","Human","Wizard","Goblin","Soldier","Dragon");
            CardType.Constant.CREATURE_TYPES.addAll(types);
            var entries=List.of(registered("A"),registered("B"),registered("C"));
            var rules=new GameRules(GameType.Constructed);
            var game=new Game(entries,rules,new Match(rules,entries,"Types"));
            var p=game.getPlayers().get(0);
            game.getPhaseHandler().devModeSet(PhaseType.MAIN2,p,false,8);
            var source=fixture(p,false,0,0,"");
            var random=new Random(42);
            for(int state=0;state<768;state++){
                var lists=new ArrayList<String>();
                var zones=List.of(ZoneType.Battlefield,ZoneType.Hand,ZoneType.Graveyard,ZoneType.Library,ZoneType.Battlefield,ZoneType.Battlefield);
                for(int group=0;group<zones.size();group++){
                    var actor=game.getPlayers().get(Math.max(group-3,0));
                    var cards=new ArrayList<Card>();
                    var pattern=new StringBuilder("-");
                    int n=random.nextInt(7);
                    for(int i=0;i<n;i++){
                        var c=fixture(actor,false,2,2,"");
                        int j=random.nextInt(types.size());
                        pattern.append(j);
                        c.setType(CardType.parse("Creature "+types.get(j),false));
                        if(!c.getType().getCreatureTypes().contains(types.get(j)))throw new AssertionError(c.getType());
                        if(state>=384 && (group==0 || group>=4)){
                            if(i==0)c.setCommander(true);
                            else if(i%2==1)c.setGamePieceType(GamePieceType.TOKEN);
                        }
                        cards.add(c);
                    }
                    lists.add(pattern.toString());
                    actor.getZone(zones.get(group)).setCards(cards);
                }
                for(int skip:List.of(0,1,3)){
                    var result=new StringBuilder();
                    int willing=0;
                    var valid=types.subList(skip,types.size());
                    for(var logic:List.of("MostProminentComputerControls","MostProminentComputerControlsOrOwns",
                            "MostProminentOppControls","MostProminentInComputerDeck",
                            "MostProminentInComputerDeckNonToken","MostProminentInComputerGraveyard")){
                        var sa=AbilityFactory.getAbility("SP$ ChooseType | Type$ Creature | Defined$ You | Cost$ 1 | AILogic$ "+logic,source);
                        sa.setActivatingPlayer(p);
                        String selected=p.getController().chooseSomeType("Creature",sa,valid,false);
                        if(!valid.contains(selected)) throw new AssertionError(selected);
                        if(SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay())willing|=1<<result.length();
                        result.append(types.indexOf(selected));
                    }
                    out.printf("%d %s %d %s %d%n",state>=384?1:0,String.join(" ",lists),skip,result,willing);
                }
            }
        }
    }
}
