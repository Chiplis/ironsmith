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

public class CurseReference extends Reference {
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

            var spell=new PaperCard(CardRules.fromScript(List.of("Name:Binding","ManaCost:2 W","Types:Enchantment Aura",
                "K:Enchant:Creature","SVar:AttachAILogic:Curse",
                "SVar:AIPreference:SacCost$Card.token,Permanent.nonLand+cmcLE2,Land.Basic",
                "S:Mode$ CantAttack,CantBlock | ValidCard$ Creature.EnchantedBy | Description$ Enchanted creature can't attack or block.",
                "A:AB$ Attach | Cost$ Sac<1/Permanent.Other/another permanent> | ValidTgts$ Creature | AILogic$ Curse | SorcerySpeed$ True | ActivationLimit$ 1 | SpellDescription$ Reattach.",
                "Oracle:Binding.")),"TST",CardRarity.Common);
            for(String mode:List.of("Default","Reckless","Cautious","Experimental")){
                profile=mode;
                for(int old:new int[]{1,4,8})for(int size:new int[]{5,8,10,11,13,16,18,21,24})
                for(int kind=0;kind<3;kind++)for(int board=0;board<4;board++){
                    var entries=List.of(registered("A"),registered("B"));
                    var rules=new GameRules(GameType.Constructed);
                    var game=new Game(entries,rules,new Match(rules,entries,"Curse"));
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    var host=Card.fromPaperCard(spell,p);
                    var x=TrickReference.creature(q,old,"");
                    var y=TrickReference.creature(q,size,kind==1?"Flying":kind==2?"Defender":"");
                    var fodder=new forge.game.card.CardCollection();
                    fodder.add(TrickReference.creature(p,1,""));
                    if((board&1)!=0)fodder.add(LandReference.land(p,4));
                    if((board&2)!=0)fodder.add(CurveReference.card(p,2));
                    var mine=new ArrayList<Card>(fodder);
                    mine.add(host);
                    p.getZone(ZoneType.Battlefield).setCards(mine);
                    q.getZone(ZoneType.Battlefield).setCards(List.of(x,y));
                    x.setSickness(false);
                    y.setSickness(false);
                    var sa=host.getSpellAbilities().stream().filter(a->a.isAbility()&&a.getApi()==forge.game.ability.ApiType.Attach).findFirst().orElseThrow();
                    sa.setActivatingPlayer(p);
                    game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,7);
                    host.attachToEntity(x,sa);
                    game.getAction().checkStaticAbilities();
                    for(int phase:new int[]{1,2}){
                        game.getPhaseHandler().devModeSet(phase==1?PhaseType.MAIN1:PhaseType.MAIN2,p,false,7);
                        sa.resetTargets();
                        MyRandom.setRandom(new Random(7));
                        var decision=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                        var pay=ComputerUtil.getCardPreference(p,host,"SacCost",fodder,sa);
                        out.printf("%s %d %d %d %d %d %d %d %d %s%n",mode,old,size,kind,phase,board,fodder.indexOf(pay),
                            ComputerUtilCard.evaluateCreature(x),ComputerUtilCard.evaluateCreature(y),
                            !decision.willingToPlay()?"-":sa.getTargetCard()==y?"new":sa.getTargetCard()==x?"old":"other");
                    }
                }
            }
        }
    }
}
