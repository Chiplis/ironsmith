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

public class RelayReference extends Reference {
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
            var enchantment=new PaperCard(CardRules.fromScript(List.of(
                "Name:Relay","Types:Enchantment","ManaCost:1","Oracle:Relay.",
                "T:Mode$ ChangesZone | Origin$ Any | Destination$ Battlefield | ValidCard$ Creature.YouCtrl | TriggerZones$ Battlefield | Execute$ Enter | TriggerDescription$ Relay.",
                "SVar:Enter:DB$ LoseLife | Defined$ Opponent | LifeAmount$ 1")),"TST",CardRarity.Common);
            var artifact=new PaperCard(CardRules.fromScript(List.of(
                "Name:Relic","Types:Artifact","ManaCost:1","Oracle:Relic.")),"TST",CardRarity.Common);
            for(int size:new int[]{0,1,2,5,16,31,32,40})for(int life:new int[]{2,4,20,60})
            for(int mana:new int[]{1,2})for(int pos=0;pos<2;pos++){
                MyRandom.setRandom(new Random(7));
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Trigger search"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                game.setAge(GameStage.Play);
                q.setLife(life,null);
                game.getPhaseHandler().devModeSet(PhaseType.MAIN2,p,false,5);
                var field=new ArrayList<Card>();
                for(int i=0;i<mana;i++)field.add(LandReference.land(p,4));
                for(int i=0;i<size;i++)field.add(Card.fromPaperCard(enchantment,p));
                p.getZone(ZoneType.Battlefield).setCards(field);
                var hand=new ArrayList<Card>();
                hand.add(MixedReference.creature(p,"Alpha",1,false));
                hand.add(pos,MixedReference.creature(p,"Beta",2,false));
                hand.add(Card.fromPaperCard(artifact,p));
                p.getZone(ZoneType.Hand).setCards(hand);
                game.getTriggerHandler().resetActiveTriggers();
                var picker=new forge.ai.simulation.SpellAbilityPicker(game,p);
                var sa=picker.chooseSpellAbilityToPlay(null);
                out.printf("%d %d %d %d %s %d%n",size,life,mana,pos,
                    sa==null?"pass":sa.getHostCard().getName(),sa==null?0:picker.getPlan().getDecisions().size());
                out.flush();
            }
        }
    }
}
