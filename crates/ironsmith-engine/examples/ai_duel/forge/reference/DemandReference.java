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

public class DemandReference extends ControlReference {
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
                var game=new Game(entries,rules,new Match(rules,entries,"Demand"));
                game.setAge(GameStage.Play);
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,6);
                var sa=spell(p);
                for(int mana=2;mana<=8;mana++)for(int seed:new int[]{7,8,13}){
                    var lands=new ArrayList<Card>();
                    for(int i=0;i<mana;i++)lands.add(LandReference.land(p,4));
                    p.getZone(ZoneType.Battlefield).setCards(lands);
                    MyRandom.setRandom(new Random(seed));
                    boolean cast=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
                    out.printf("X %d %d %d %d %d%n",n,mana,seed,cast?sa.getXManaCostPaid():-1,MyRandom.getRandom().nextInt(100));
                    AiCardMemory.clearMemorySet(p,AiCardMemory.MemorySet.PAYS_TAP_COST);
                }
                if(n!=2)continue;
                var choice=sa.getAdditionalAbility("RepeatSubAbility");
                choice.setActivatingPlayer(p);
                for(String board:List.of("-","L","B","1","3","6","31","A","E","W","L2B"))
                for(String hand:List.of("-","1","3","L","L1","321","LLLLLLLL"))
                for(int life:new int[]{3,5,6,7,12,20}){
                    var held=field(q,hand);
                    field(q,board);
                    q.getZone(ZoneType.Hand).setCards(held);
                    if(q.getCardsIn(ZoneType.Battlefield).size()!=board.replace("-","").length()
                            || q.getCardsIn(ZoneType.Hand).size()!=hand.replace("-","").length())throw new AssertionError(board+" "+hand);
                    q.setLife(life,null);
                    var priorHand=q.getCardsIn(ZoneType.Hand).size();
                    var priorBoard=q.getCardsIn(ZoneType.Battlefield).size();
                    new forge.game.ability.effects.ChooseGenericEffect().resolve(choice);
                    int result=q.getLife()<life?-1:q.getCardsIn(ZoneType.Hand).size()<priorHand?1:
                        q.getCardsIn(ZoneType.Battlefield).size()<priorBoard?0:-2;
                    out.printf("P %s %s %d %d%n",board,hand,life,result);
                    AiCardMemory.clearMemorySet(q,AiCardMemory.MemorySet.PAYS_SAC_COST);
                }
            }
        }
    }

    static forge.game.spellability.SpellAbility spell(Player p) {
        var host=Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of(
            "Name:Demand","ManaCost:X G G","Types:Sorcery",
            "A:SP$ Repeat | Cost$ X G G | MaxRepeat$ X | RepeatSubAbility$ Choice | AILogic$ MaxX | SpellDescription$ Repeat.",
            "SVar:Choice:DB$ GenericChoice | Defined$ Opponent | TempRemember$ Chooser | Choices$ Sac,Discard | FallbackAbility$ Loss | AILogic$ PayUnlessCost",
            "SVar:Sac:DB$ LoseLife | Defined$ Remembered | LifeAmount$ 3 | UnlessCost$ Sac<1/Permanent.nonLand/nonland permanent> | UnlessPayer$ Remembered",
            "SVar:Discard:DB$ LoseLife | Defined$ Remembered | LifeAmount$ 3 | UnlessCost$ Discard<1/Card> | UnlessPayer$ Remembered",
            "SVar:Loss:DB$ LoseLife | Defined$ Remembered | LifeAmount$ 3",
            "SVar:X:Count$xPaid","Oracle:Repeat.")),"TST",CardRarity.Common),p);
        p.getZone(ZoneType.Hand).setCards(List.of(host));
        var sa=host.getFirstSpellAbility();sa.setActivatingPlayer(p);
        return sa;
    }
}
