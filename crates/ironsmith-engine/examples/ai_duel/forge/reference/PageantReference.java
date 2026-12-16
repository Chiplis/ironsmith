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

public class PageantReference extends Reference {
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

            String[] abilities={
                "AnimateAll | ValidCards$ Land.YouCtrl | Power$ 3 | Toughness$ 3 | Types$ Creature",
                "AnimateAll | ValidCards$ Creature.YouCtrl | Power$ 3 | Toughness$ 3",
                "AnimateAll | ValidCards$ Creature.OppCtrl | Power$ 0 | Toughness$ 1",
                "AnimateAll | ValidCards$ Creature | RemoveKeywords$ Flying",
                "AnimateAll | ValidCards$ Creature.OppCtrl | RemoveKeywords$ Indestructible",
                "TapOrUntapAll | ValidCards$ Creature",
                "AnimateAll | ValidCards$ Planeswalker.YouCtrl | Power$ 4 | Toughness$ 4 | Keywords$ Flying | Types$ Creature,Dragon | AILogic$ Always",
                "AnimateAll | ValidCards$ Creature.YouCtrl | Power$ 10 | Toughness$ 10 | Keywords$ Trample | AILogic$ CreatureAdvantage"
            };
            for(String style:List.of("Default","Cautious","Reckless","Experimental")){
                profile=style;
                for(int board=0;board<6;board++)for(int other=0;other<4;other++)
                for(int phase=0;phase<2;phase++)for(int seed:new int[]{1,9,67}){
                    var entries=List.of(registered("A"),registered("B"));
                    var rules=new GameRules(GameType.Constructed);
                    var game=new Game(entries,rules,new Match(rules,entries,"Pageant"));
                    game.setAge(GameStage.Play);
                    var p=game.getPlayers().get(0);var q=game.getPlayers().get(1);
                    game.getPhaseHandler().devModeSet(phase==0?PhaseType.MAIN1:PhaseType.MAIN2,p,false,6);
                    var army=new ArrayList<Card>();
                    army.add(LandReference.land(p,4));
                    if(board>0){
                        var unit=fixture(p,false,3,3,"");
                        unit.setTapped(board==2);
                        unit.setSickness(board==3);
                        army.add(unit);
                    }
                    if(board>=4){
                        var unit=fixture(p,false,2,2,board==5?"Flying":"");
                        unit.setSickness(false);
                        army.add(unit);
                    }
                    p.getZone(ZoneType.Battlefield).setCards(army);
                    if(other!=0)q.getZone(ZoneType.Battlefield).setCards(List.of(fixture(q,false,other+1,other+1,"")));
                    for(int k=0;k<abilities.length;k++){
                        var card=Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of(
                            "Name:Pageant","ManaCost:3","Types:Sorcery",
                            "A:SP$ "+abilities[k]+" | Cost$ 3 | SpellDescription$ Change.","Oracle:Change.")),
                            "TST",CardRarity.Common),p);
                        p.getZone(ZoneType.Hand).setCards(List.of(card));
                        var sa=card.getFirstSpellAbility();sa.setActivatingPlayer(p);
                        MyRandom.setRandom(new Random(seed));
                        boolean cast=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
                        out.printf("%s %d %d %d %d %d %d %d%n",style,board,other,phase,seed,k,cast?1:0,MyRandom.getRandom().nextInt(100));
                    }
                }
            }
        }
    }
}
