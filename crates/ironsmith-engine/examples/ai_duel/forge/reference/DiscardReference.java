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

public class DiscardReference extends Reference {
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

            var forest=new PaperCard(CardRules.fromScript(List.of("Name:Forest","ManaCost:no cost","Types:Basic Land Forest","Oracle:")),"TST",CardRarity.Common);
            var spells=new ArrayList<PaperCard>();
            for(String api:List.of("ValidTgts$ Opponent","ValidTgts$ Player","Defined$ Opponent")){
                for(String n:List.of("X","2")){
                    String cost=n.equals("X")?"X 1":"2";
                    var script=CardRules.fromScript(List.of("Name:Loss","ManaCost:"+cost,"Types:Sorcery",
                        "A:SP$ Discard | Cost$ "+cost+" | "+api+" | NumCards$ "+n+" | Mode$ TgtChoose | SpellDescription$ Discard.",
                        "SVar:X:Count$xPaid","Oracle:Discard."));
                    spells.add(new PaperCard(script,"TST",CardRarity.Common));
                }
            }
            for(int seats=2;seats<=4;seats++){
                for(int phase=1;phase<=2;phase++)for(int mana:new int[]{1,2,4,7})
                for(int who=0;who<seats;who++)for(int n:new int[]{1,3,7}){
                    var entries=List.of(registered("A"),registered("B"),registered("C"),registered("D")).subList(0,seats);
                    var rules=new GameRules(GameType.Constructed);
                    var game=new Game(entries,rules,new Match(rules,entries,"Discard"));
                    var players=game.getPlayers();
                    var p=players.get(0);
                    var lands=new ArrayList<Card>();
                    for(int l=0;l<mana;l++)lands.add(Card.fromPaperCard(forest,p));
                    p.getZone(ZoneType.Battlefield).setCards(lands);
                    players.get(seats-1).setLife(10,null);
                    for(int seat=1;seat<seats;seat++){
                        var q=players.get(seat);
                        var hand=new ArrayList<Card>();
                        if(seat==who)for(int i=0;i<n;i++)hand.add(fixture(q,false,1,1,""));
                        q.getZone(ZoneType.Hand).setCards(hand);
                    }
                    game.getPhaseHandler().devModeSet(phase==1?PhaseType.MAIN1:PhaseType.MAIN2,p,false,6);
                    for(int k=0;k<spells.size();k++){
                        var card=Card.fromPaperCard(spells.get(k),p);
                        p.getZone(ZoneType.Hand).setCards(List.of(card));
                        var sa=card.getFirstSpellAbility();
                        sa.setActivatingPlayer(p);
                        MyRandom.setRandom(new Random(7));
                        var result=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                        boolean cast=result.willingToPlay();
                        var target=sa.getTargets().getFirstTargetedPlayer();
                        out.printf("%d %d %d %d %d %d %d %d %d %d%n",seats,phase,mana,who,n,k,cast?1:0,
                            cast&&target!=null?players.indexOf(target):-1,cast&&k%2==0?sa.getXManaCostPaid():0,
                            MyRandom.getRandom().nextInt(100));
                    }
                }
            }
        }
    }
}
