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

public class PursuitReference extends ControlReference {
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
            for(int n:new int[]{2,4}){
                var entries=List.of(registered("A"),registered("B"),registered("C"),registered("D")).subList(0,n);
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Pursuit"));
                game.setAge(GameStage.Play);
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,6);
                var host=Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of(
                    "Name:Pursuit","ManaCost:4","Types:Artifact",
                    "A:AB$ Repeat | Cost$ XMin1 X T | ValidTgts$ Opponent | MaxRepeat$ X | RepeatSubAbility$ Mill | AILogic$ MaxXAtOppEOT | SpellDescription$ Mill.",
                    "SVar:Mill:DB$ Mill | NumCards$ 1 | Defined$ Targeted",
                    "SVar:X:Count$xPaid","Oracle:Mill.")),"TST",CardRarity.Common),p);
                var sa=host.getSpellAbilities().stream().filter(x->x.getApi()==forge.game.ability.ApiType.Repeat).findFirst().orElseThrow();
                sa.setActivatingPlayer(p);
                for(int phase=0;phase<=1;phase++)
                for(int extra=0;extra<(phase==0?1:3);extra++)
                for(int mana:new int[]{0,1,3,6})
                for(int turn=0;turn<n;turn++)
                for(int life:new int[]{6,20})
                for(int seed:new int[]{7,8,13,127}){
                    var lands=new ArrayList<Card>();
                    for(int i=0;i<mana;i++)lands.add(LandReference.land(p,4));
                    lands.add(host);
                    p.getZone(ZoneType.Battlefield).setCards(lands);
                    q.setLife(life,null);
                    var ph=game.getPhaseHandler();
                    ph.devModeSet(phase==0?PhaseType.MAIN2:PhaseType.END_OF_TURN,game.getPlayers().get(turn),false,6);
                    if(extra>0 && mana==0 && turn==0 && life==6 && seed==7)ph.addExtraTurn(extra==1?p:q);
                    if(ph.getNextTurn()!=(extra==0?game.getPlayers().get((turn+1)%n):extra==1?p:q))
                        throw new AssertionError("next turn");
                    MyRandom.setRandom(new Random(seed));
                    sa.resetTargets();
                    boolean cast=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
                    int target=cast?game.getPlayers().indexOf(sa.getTargets().getFirstTargetedPlayer()):-1;
                    out.printf("%d %d %d %d %d %d %d %d %d %d%n",n,mana,turn,phase,extra,life,seed,
                        cast?sa.getXManaCostPaid():-1,target,MyRandom.getRandom().nextInt(100));
                    AiCardMemory.clearMemorySet(p,AiCardMemory.MemorySet.PAYS_TAP_COST);
                }
            }
        }
    }
}
