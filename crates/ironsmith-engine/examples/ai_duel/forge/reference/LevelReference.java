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

public class LevelReference extends Reference {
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

            String[] effects={
                "Draw | NumCards$ 2",
                "ChangeZone | Origin$ Graveyard | Destination$ Battlefield | ValidTgts$ Creature.YouOwn",
                "ChangeZone | Origin$ Graveyard | Destination$ Hand | ValidTgts$ Instant.YouOwn,Sorcery.YouOwn",
                "ChangeZone | Origin$ Battlefield | Destination$ Hand | ValidTgts$ Permanent.nonLand | TargetMin$ 0 | TargetMax$ 1",
                "CopyPermanent | ValidTgts$ Permanent.token+YouCtrl",
                "GainLife | LifeAmount$ 3 | Defined$ You",
                "PutCounter | CounterType$ P1P1 | CounterNum$ 2 | ValidTgts$ Creature.YouCtrl",
                "Destroy | ValidTgts$ Creature.OppCtrl",
                "Draw | NumCards$ 1 | Defined$ You"
            };
            for(int k=0;k<effects.length;k++){
                var template=new PaperCard(CardRules.fromScript(List.of("Name:Study","ManaCost:W","Types:Enchantment Class",
                    "K:Class:2:2 W:AddTrigger$ TriggerClassLevel",
                    "SVar:TriggerClassLevel:Mode$ ClassLevelGained | ClassLevel$ 2 | ValidCard$ Card.Self | TriggerZones$ Battlefield | Execute$ Reward | Secondary$ True | TriggerDescription$ When this Class becomes level 2, gain a reward.",
                    "SVar:Reward:DB$ "+effects[k],"Oracle:Study.")),"TST",CardRarity.Common);
                for(int phase:new int[]{1,2})for(int board=0;board<16;board++)
                for(int size:new int[]{0,1,2,6,12}){
                    var entries=List.of(registered("A"),registered("B"));
                    var rules=new GameRules(GameType.Constructed);
                    var game=new Game(entries,rules,new Match(rules,entries,"Level"));
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    var host=Card.fromPaperCard(template,p);
                    if(host.getStaticAbilities().isEmpty())throw new AssertionError("missing grant");
                    var own=new ArrayList<Card>();
                    own.add(host);
                    if((board&1)!=0)own.add(TrickReference.creature(p,2,""));
                    if((board&2)!=0){
                        var token=TrickReference.creature(p,3,"");
                        token.setTokenCard(true);
                        own.add(token);
                    }
                    p.getZone(ZoneType.Battlefield).setCards(own);
                    if((board&4)!=0)q.getZone(ZoneType.Battlefield).setCards(List.of(TrickReference.creature(q,4,"")));
                    if((board&8)!=0){
                        var spell=fixture(p,false,0,0,"");
                        spell.setType(CardType.parse("Instant",false));
                        p.getZone(ZoneType.Graveyard).setCards(List.of(TrickReference.creature(p,3,""),spell));
                    }
                    var pile=new ArrayList<Card>();
                    for(int i=0;i<size;i++)pile.add(fixture(p,false,1,1,""));
                    p.getZone(ZoneType.Library).setCards(pile);
                    game.getPhaseHandler().devModeSet(phase==1?PhaseType.MAIN1:PhaseType.MAIN2,p,false,6);
                    var sa=forge.game.ability.AbilityFactory.getAbility("AB$ ClassLevelUp | Cost$ 2 W | ClassLevel$ EQ1 | SorcerySpeed$ True | SpellDescription$ Level 2",host);
                    sa.setActivatingPlayer(p);
                    MyRandom.setRandom(new Random(7));
                    var result=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                    out.printf("%d %d %d %d %d %d%n",k,phase,board,size,result.willingToPlay()?1:0,MyRandom.getRandom().nextInt(100));
                }
            }
        }
    }
}
