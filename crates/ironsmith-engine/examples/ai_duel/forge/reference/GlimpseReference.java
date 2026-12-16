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

public class GlimpseReference extends Reference {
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

            profile="Default";
            String[] effects={
                "NoReveal$ True",
                "NoReveal$ True | PeekAmount$ 5 | ValidTgts$ Player",
                "NoReveal$ True | ValidTgts$ Opponent",
                "NoPeek$ True | ValidTgts$ Opponent",
                "NoReveal$ True | PeekAmount$ X",
                "NoReveal$ True | PeekAmount$ X | ValidTgts$ Player"
            };
            for(int size:new int[]{2,4}){
                var entries=List.of(registered("A"),registered("B"),registered("C"),registered("D")).subList(0,size);
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Glimpse"));
                game.setAge(GameStage.Play);
                var players=game.getPlayers();
                for(int who=0;who<size;who++){
                    var p=players.get(who);
                    for(int step=0;step<3;step++){
                        var active=step==0?p:players.get((who+1)%size);
                        game.getPhaseHandler().devModeSet(step==2?PhaseType.END_OF_TURN:PhaseType.MAIN1,active,false,6);
                        for(int board=0;board<(1<<size);board++){
                            for(int i=0;i<size;i++){
                                var q=players.get(i);
                                var cards=new ArrayList<Card>();
                                if((board&(1<<i))!=0)cards.add(LandReference.land(q,4));
                                q.getZone(ZoneType.Library).setCards(cards);
                            }
                            for(int mana:new int[]{1,2,5}){
                                var field=new ArrayList<Card>();
                                for(int i=0;i<mana;i++)field.add(LandReference.land(p,4));
                                p.getZone(ZoneType.Battlefield).setCards(field);
                                for(int k=0;k<effects.length;k++){
                                    if(k<4 && mana!=2)continue;
                                    String cost=k>=4?"X G":"1";
                                    var card=Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of(
                                        "Name:Glimpse","ManaCost:"+cost,"Types:Instant",
                                        "A:SP$ PeekAndReveal | "+effects[k]+" | Cost$ "+cost+" | SpellDescription$ Look.",
                                        "SVar:X:Count$xPaid","Oracle:Look.")),"TST",CardRarity.Common),p);
                                    p.getZone(ZoneType.Hand).setCards(List.of(card,LandReference.land(p,4)));
                                    var sa=card.getFirstSpellAbility();sa.setActivatingPlayer(p);
                                    for(int i=0;i<size;i++)players.get(i).setLife(i==0 && mana==2?6:20,null);
                                    MyRandom.setRandom(new Random(7+board));
                                    boolean cast=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
                                    int chosen=sa.getTargets().isEmpty()?-1:players.indexOf(sa.getTargets().getFirstTargetedPlayer());
                                    out.printf("%d %d %d %d %d %d %d %d %d %d%n",size,who,step,board,mana,k,
                                        cast?1:0,chosen,cast&&k>=4?sa.getXManaCostPaid():-1,MyRandom.getRandom().nextInt(100));
                                    AiCardMemory.clearMemorySet(p,AiCardMemory.MemorySet.PAYS_TAP_COST);
                                }
                            }
                        }
                    }
                    p.getZone(ZoneType.Battlefield).setCards(List.of());
                }
            }
        }
    }
}
