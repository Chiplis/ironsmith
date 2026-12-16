// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.phase.PhaseType;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class VoteReference extends Reference {
    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        var tokens=java.nio.file.Files.createTempDirectory("forge-tokens");
        tokens.toFile().deleteOnExit();
        String[] scripts={"w_1_1_soldier"};
        for(String script:scripts){
            var file=script+".txt";
            java.nio.file.Files.copy(java.nio.file.Path.of(args[0],"tokenscripts",file),tokens.resolve(file));
            tokens.resolve(file).toFile().deleteOnExit();
        }
        var edition=java.nio.file.Files.createTempDirectory("forge-edition");
        edition.toFile().deleteOnExit();
        var file="Commander Masters.txt";
        java.nio.file.Files.copy(java.nio.file.Path.of(args[0],"editions",file),edition.resolve(file));
        edition.resolve(file).toFile().deleteOnExit();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),new forge.CardStorageReader(tokens.toString(),null,false),null,null,edition.toString(),path,path,path,"LATEST_ART_ALL_EDITIONS",false,true,false,false);
        try(var out=new PrintWriter(args[1])){
            String[] logic={"Torture","Always","DeathOrTaxes","CarnageOrHomage","GraceOrCondemnation","FeatherOrQuill","SproutOrHarvest","StrengthOrNumbers","Judgment","","Protection"};
            for(int n=2;n<=4;n++){
                var players=new ArrayList<forge.game.player.RegisteredPlayer>();
                for(int i=0;i<n;i++)players.add(registered("P"+i));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(players,rules,new Match(rules,players,"Vote"));
                for(int controller=0;controller<n;controller++){
                    var p=game.getPlayers().get(controller);
                    game.getPhaseHandler().devModeSet(PhaseType.MAIN2,p,false,6);
                    var text=CardRules.fromScript(List.of("Name:Governor","ManaCost:3","Types:Creature Soldier","PT:2/2","Oracle:"));
                    var host=Card.fromPaperCard(new PaperCard(text,"CMM",CardRarity.Common),p);
                    var choices=List.of(
                        forge.game.ability.AbilityFactory.getAbility("DB$ PutCounter | CounterNum$ 1 | CounterType$ P1P1 | SpellDescription$ One",host),
                        forge.game.ability.AbilityFactory.getAbility("DB$ Token | TokenScript$ w_1_1_soldier | TokenAmount$ 1 | TokenOwner$ You | SpellDescription$ Two",host));
                    choices.forEach(sa->sa.setActivatingPlayer(p));
                    var colors=new ArrayList<Object>();
                    for(String color:List.of("Blue","Black","Red","Green")){
                        var option=forge.game.ability.AbilityFactory.getAbility("DB$ Pump | NumAtt$ 1 | NumDef$ 1 | SpellDescription$ "+color,host);
                        option.setActivatingPlayer(p);
                        colors.add(option);
                    }
                    var abilities=new ArrayList<forge.game.spellability.SpellAbility>();
                    for(String kind:logic){
                        var sa=forge.game.ability.AbilityFactory.getAbility("SP$ Vote | Cost$ 2 | Defined$ Player"+(kind.isEmpty()?"":" | AILogic$ "+kind)+(kind.equals("Judgment")?" | VoteCard$ Permanent.nonLand+YouDontCtrl":"")+" | SpellDescription$ Vote",host);
                        sa.setActivatingPlayer(p);
                        abilities.add(sa);
                    }
                    for(int k=0;k<8;k++){
                        for(int i=0;i<n;i++){
                            var who=game.getPlayers().get(i);
                            var board=new ArrayList<Card>();
                            var grave=new ArrayList<Card>();
                            var hand=new ArrayList<Card>();
                            var deck=new ArrayList<Card>();
                            if(i==controller)board.add(host);
                            for(int j=0;j<((k==0)?0:(k+i*3)%5);j++)board.add(fixture(who,false,j+1,j+1,""));
                            for(int j=0;j<((k==0)?0:(k+i*2)%3);j++)grave.add(fixture(who,false,2,2,""));
                            for(int j=0;j<k%4;j++)hand.add(fixture(who,false,2,2,""));
                            for(int j=0;j<k%5;j++)deck.add(fixture(who,true,0,0,""));
                            for(int j=0;j<board.size();j++)board.get(j).setColor(new String[]{"Blue","Black","Red","Green"}[(i+j+k)%4]);
                            who.getZone(ZoneType.Battlefield).setCards(board);
                            who.getZone(ZoneType.Graveyard).setCards(grave);
                            who.getZone(ZoneType.Hand).setCards(hand);
                            who.getZone(ZoneType.Library).setCards(deck);
                        }
                        var candidates=List.of(fixture(p,false,1,1,""),fixture(p,false,3,3,""),fixture(p,false,2,2,""));
                        for(int seat=0;seat<n;seat++)for(int prior:new int[]{0,1,2,3,4}){
                            var voter=game.getPlayers().get(seat);
                            var line=new StringBuilder();
                            for(int i=0;i<logic.length;i++){
                                var menu=new ArrayList<Object>(i==8?candidates:i==10?colors:choices);
                                var votes=com.google.common.collect.ArrayListMultimap.<Object,forge.game.player.Player>create();
                                for(int j=0;j<prior;j++)votes.put(menu.get((j+prior)%2),p);
                                MyRandom.setRandom(new Random(k%2==0?4096:7));
                                Object pick=voter.getController().vote(abilities.get(i),"",menu,votes,voter,false);
                                line.append(" ").append(menu.indexOf(pick));
                            }
                            for(PhaseType phase:new PhaseType[]{PhaseType.MAIN1,PhaseType.MAIN2}){
                                game.getPhaseHandler().devModeSet(phase,p,false,6);
                                for(int i:new int[]{0,1,2,8,9}){
                                    var sa=abilities.get(i);
                                    line.append(" ").append(SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay()?1:0);
                                }
                            }
                            out.printf("%d %d %d %d %d%s%n",n,controller,k,seat,prior,line);
                        }
                    }
                }
            }
        }
    }
}
