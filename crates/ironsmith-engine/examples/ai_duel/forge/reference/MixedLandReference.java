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

public class MixedLandReference extends Reference {
    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        for(String b:LandReference.names)CardType.Constant.BASIC_TYPES.add(b);
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        try(var out=new PrintWriter(args[1])){

            var select=AiController.class.getDeclaredMethod("chooseBestLandToPlay",forge.game.card.CardCollection.class);
            select.setAccessible(true);
            var hold=AiController.class.getDeclaredMethod("isSafeToHoldLandDropForMain2",Card.class);
            hold.setAccessible(true);
            var players=List.of(registered("A"),registered("B"));
            var rules=new GameRules(GameType.Constructed);
            var game=new Game(players,rules,new Match(rules,players,"Mixed"));
            var p=game.getPlayers().get(0);
            var ai=((PlayerControllerAi)p.getController()).getAi();
            game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,7);
            for(int board=0;board<9;board++){
                var lands=new ArrayList<Card>();
                if(board>0)lands.add(make(p,board==1?0:board==2?4:board==3?3:board==4?1:board==5?7:board==6?8:board==7?9:10));
                if(board>=4)lands.add(make(p,2));
                if(board==8)for(int j=0;j<6;j++)lands.add(make(p,0));
                p.getZone(ZoneType.Battlefield).setCards(lands);
                for(Card c:lands)c.setSickness(false);
                for(int first=0;first<=6;first++)for(int second=0;second<=6;second++){
                    if(first==second)continue;
                    for(int cost:new int[]{-1,0,1,2,3,4,5,6}){
                        var hand=new ArrayList<Card>();
                        var a=make(p,first);
                        var b=make(p,second);
                        hand.add(a);
                        hand.add(b);
                        if(cost>=0){
                            if(cost==1)hand.add(LandReference.spell(p,4));
                            else {
                                var s=fixture(p,false,1,1,"");
                                s.setManaCost(forge.card.mana.ManaCost.get(cost));
                                hand.add(s);
                            }
                        }
                        p.getZone(ZoneType.Hand).setCards(hand);
                        MyRandom.setRandom(new Random(7));
                        var pick=(Card)select.invoke(ai,new forge.game.card.CardCollection(List.of(a,b)));
                        int delay=(boolean)hold.invoke(ai,pick)?1:0;
                        out.printf("%d %d %d %d %d %d %d%n",board,first,second,cost,pick==a?0:1,delay,ComputerUtilMana.getAvailableManaEstimate(p,true));
                    }
                }
            }
        }
    }

    static Card make(Player p,int kind){
        if(kind==0)return LandReference.land(p,4);
        if(kind==1)return LandReference.land(p,1);
        var lines=new ArrayList<String>();
        lines.add("Name:Site"+kind);
        lines.add("ManaCost:"+(kind>=7?"1":"no cost"));
        lines.add("Types:"+(kind>=7?"Artifact":"Land"));
        if(kind==2||kind==5)lines.add("A:AB$ Mana | Cost$ T | Produced$ Combo G U | SpellDescription$ Add {G} or {U}.");
        if(kind==3||kind==8)lines.add("A:AB$ Mana | Cost$ T | Produced$ C | Amount$ 2 | SpellDescription$ Add {C}{C}.");
        if(kind==4)lines.add("A:AB$ Mana | Cost$ T | Produced$ G U | SpellDescription$ Add {G}{U}.");
        if(kind==5){
            lines.add("R:Event$ Moved | ValidCard$ Card.Self | Destination$ Battlefield | ReplacementResult$ Updated | ReplaceWith$ ETBTapped | Description$ CARDNAME enters tapped.");
            lines.add("SVar:ETBTapped:DB$ Tap | Defined$ Self | ETB$ True");
        }
        if(kind==6||kind==7)lines.add("A:AB$ Mana | Cost$ T | Produced$ G | SpellDescription$ Add {G}.");
        if(kind==6)lines.add("A:AB$ Draw | Cost$ 2 T | NumCards$ 1 | SpellDescription$ Draw a card.");
        if(kind==9||kind==10){
            lines.add("T:Mode$ ChangesZone | Origin$ Any | Destination$ Battlefield | ValidCard$ "+(kind==9?"Creature":"Land")+".YouCtrl | Execute$ Gain | TriggerDescription$ Gain life.");
            lines.add("SVar:Gain:DB$ GainLife | LifeAmount$ 1");
        }
        lines.add("Oracle:Site");
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),p);
    }
}
