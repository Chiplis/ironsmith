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

public class NyxReference extends Reference {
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
            var cardRules=CardRules.fromScript(List.of("Name:Nykthos, Shrine to Nyx","ManaCost:no cost","Types:Legendary Land",
                    "A:AB$ Mana | Cost$ T | Produced$ C | SpellDescription$ Add {C}.",
                    "A:AB$ ChooseColor | Cost$ 2 T | SubAbility$ DBMana | AILogic$ MostProminentComputerControls | AINoRecursiveCheck$ True | SpellDescription$ Choose a color.",
                    "SVar:DBMana:DB$ Mana | Produced$ Chosen | Amount$ X | SubAbility$ DBCleanup",
                    "SVar:DBCleanup:DB$ Cleanup | ClearChosenColor$ True","SVar:X:Count$Devotion.Chosen","Oracle:Test"));
            var entries=List.of(registered("A"),registered("B"));
            var rules=new GameRules(GameType.Constructed);
            var game=new Game(entries,rules,new Match(rules,entries,"Nyx"));
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            var source=Card.fromPaperCard(new PaperCard(cardRules,"TST",CardRarity.Rare),p);
            var sa=source.getSpellAbilities().stream().filter(a->a.hasParam("AILogic")).findFirst().get();
            sa.setActivatingPlayer(p);
            for(String colors:List.of("-","WW","WWW","WWWW","BBBBB","RRRR","GGGGUU","UUUUGGGG","RRRRWWWW","RGUGUGG"))
            for(int forests:new int[]{2,3,5}){
                var field=new ArrayList<Card>();
                field.add(source);
                for(int i=0;i<forests;i++)field.add(LandReference.land(p,4));
                if(!colors.equals("-"))for(char c:colors.toCharArray())field.add(LandReference.spell(p,"WUBRG".indexOf(c)));
                p.getZone(ZoneType.Battlefield).setCards(field);
                for(String cost:List.of("-","0","1","3","4","5","6","7","8","W","U","B","R","G","4 G","2 G U","3 G W","R R","7 R")){
                    var hand=new ArrayList<Card>();
                    if(!cost.equals("-")){
                        var unit=CardRules.fromScript(List.of("Name:Bear","ManaCost:"+cost,"Types:Creature","PT:2/2","Oracle:Bear."));
                        var bear=Card.fromPaperCard(new PaperCard(unit,"TST",CardRarity.Common),p);
                        bear.getSpellPermanent().setActivatingPlayer(p);
                        hand.add(bear);
                    }
                    p.getZone(ZoneType.Hand).setCards(hand);
                    for(int phase=0;phase<4;phase++){
                        game.getPhaseHandler().devModeSet(phase==0?PhaseType.MAIN1:phase==1?PhaseType.MAIN2:PhaseType.END_OF_TURN,phase==3?q:p,false,7);
                        MyRandom.setRandom(new Random(7));
                        var choice=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                        var selected=ComputerUtilCard.chooseColor(sa,1,1,List.of("white","blue","black","red","green"));
                        out.printf("%s %d %s %d %d %d%n",colors,forests,cost.replace(" ",""),phase,choice.willingToPlay()?1:0,MagicColor.fromName(selected.get(0)));
                    }
                }
            }
        }
    }
}
