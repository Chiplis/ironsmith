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

public class FaceReference extends Reference {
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

            String[] keys={"","Flying","First Strike","Deathtouch","Double Strike","Vigilance","Defender","Indestructible"};
            for(int face=0;face<2;face++)for(int key=0;key<keys.length;key++)for(int size=1;size<=5;size++)
            for(int blocker:new int[]{0,1,2,3,5})for(int stage=0;stage<4;stage++){
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Turn face"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                var ph=game.getPhaseHandler();
                ph.devModeSet(stage==0?PhaseType.MAIN1:stage==1?PhaseType.COMBAT_DECLARE_BLOCKERS:PhaseType.MAIN2,
                              stage==3?q:p,false,6);
                var unit=TrickReference.creature(p,size,keys[key]);
                p.getZone(ZoneType.Battlefield).setCards(List.of(unit));
                if(blocker>0){
                    var other=TrickReference.creature(q,blocker,"");
                    q.getZone(ZoneType.Battlefield).setCards(List.of(other));
                    other.setSickness(false);
                }
                unit.setSickness(false);
                if(face==1)unit.turnFaceDown(true);
                var mode=face==1?"TurnFaceUp":"TurnFaceDown";
                var sa=forge.game.ability.AbilityFactory.getAbility("AB$ SetState | Cost$ 0 | Mode$ "+mode+" | Defined$ Self | SpellDescription$ Turn.",unit);
                sa.setActivatingPlayer(p);
                if(stage==1){
                    var combat=new Combat(p);
                    ph.setCombat(combat);
                    combat.addAttacker(unit,q);
                    combat.setBlocked(unit,false);
                }
                MyRandom.setRandom(new Random(7));
                boolean will=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
                out.printf("%d %d %d %d %d %d %d %d%n",face,key,size,blocker,stage,will?1:0,
                           ComputerUtilCard.evaluateCreature(unit),MyRandom.getRandom().nextInt(100));
            }
        }
    }
}
