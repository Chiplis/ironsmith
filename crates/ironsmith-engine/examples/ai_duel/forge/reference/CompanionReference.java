// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.game.ability.AbilityFactory;
import forge.game.spellability.SpellAbility;
import forge.game.ability.effects.SkipPhaseEffect;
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

public class CompanionReference extends ControlReference {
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

            for(String mode:List.of("Default")){
                profile=mode;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Generic"));
                game.setAge(GameStage.Play);
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,6);
                var pool=new ArrayList<Card>();
                for(String rule:List.of("Card.cmcM20","Card.cmcGE3,Land","Special:UniqueNames",
                        "Special:SharesCardType","Special:UniqueManaSymbols","Special:DeckSizePlus20")){
                    var c=Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of(
                        "Name:Candidate"+pool.size(),"ManaCost:3","Types:Creature","PT:3/3",
                        "K:Companion:"+rule+":Test.","Oracle:Test.")),"TST",CardRarity.Common),p);
                    pool.add(c);
                }
                for(String pattern:List.of("2","3","12","345","L1234","4AB","LL","LL2B","LL22","31E4","1A25E","L45W","24AA","11L3L1","LLLL3","L".repeat(80))){
                    var deck=field(p,pattern);
                    field(p,"-");
                    p.getZone(ZoneType.Library).setCards(deck);
                    int mask=0;
                    for(int i=0;i<pool.size();i++){
                        p.getZone(ZoneType.Sideboard).setCards(List.of(pool.get(i)));
                        if(p.assignCompanion(game,p.getController())==pool.get(i))mask|=1<<i;
                    }
                    p.getZone(ZoneType.Sideboard).setCards(pool);
                    MyRandom.setRandom(new Random(7));
                    var chosen=p.assignCompanion(game,p.getController());
                    if(chosen==null?mask!=0:(mask&(1<<pool.indexOf(chosen)))==0)throw new AssertionError(pattern);
                    out.printf("C %s %d %d%n",pattern,mask,MyRandom.getRandom().nextInt(100));
                }
                p.getZone(ZoneType.Sideboard).setCards(List.of());
                var host=pool.get(0);
                p.getZone(ZoneType.Command).setCards(List.of(host));
                var sa=AbilityFactory.getAbility("ST$ ChangeZone | Cost$ 3 | Defined$ Self | Origin$ Command | Destination$ Hand | SorcerySpeed$ True | ActivationZone$ Command | SpellDescription$ Companion",host);
                sa.setActivatingPlayer(p);
                for(int phase=0;phase<=1;phase++) for(int mana:new int[]{3,4,6,10})
                for(String hand:List.of("-","L","3","12","345","LLL","LL34","LLL1234","LLL33333"))
                for(int seed:new int[]{7,8,13}){
                    var held=field(p,hand);
                    p.getZone(ZoneType.Hand).setCards(held);
                    var lands=new ArrayList<Card>();
                    for(int i=0;i<mana;i++)lands.add(LandReference.land(p,4));
                    p.getZone(ZoneType.Battlefield).setCards(lands);
                    game.getPhaseHandler().devModeSet(phase==0?PhaseType.MAIN1:PhaseType.MAIN2,p,false,7);
                    MyRandom.setRandom(new Random(seed));
                    var decision=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                    out.printf("A %d %d %s %d %d %d%n",phase,mana,hand,seed,decision.willingToPlay()?1:0,MyRandom.getRandom().nextInt(100));
                    AiCardMemory.clearMemorySet(p,AiCardMemory.MemorySet.PAYS_TAP_COST);
                }
            }
        }
    }
}
