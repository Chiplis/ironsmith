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

public class AmbushReference extends Reference {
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

            for(String name:List.of("Default","Cautious","Reckless","Experimental")){
                profile=name;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Ambush"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                var enemy=CurveReference.card(q,3);
                var unit=CurveReference.card(p,2);
                q.getZone(ZoneType.Battlefield).setCards(List.of(enemy));
                p.getZone(ZoneType.Battlefield).setCards(List.of(unit));
                enemy.setSickness(false);
                unit.setSickness(false);
                var phases=List.of(PhaseType.UPKEEP,PhaseType.MAIN1,PhaseType.COMBAT_BEGIN,PhaseType.COMBAT_DECLARE_ATTACKERS,
                        PhaseType.COMBAT_DECLARE_BLOCKERS,PhaseType.MAIN2,PhaseType.END_OF_TURN);
                for(String mode:List.of("True","BlockOnly")){
                    var lines=List.of("Name:Scout","ManaCost:2","Types:Creature","PT:2/2","Oracle:Flash","K:Flash","SVar:AmbushAI:"+mode);
                    var card=Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),p);
                    var sa=card.getSpellPermanent();
                    sa.setActivatingPlayer(p);
                    p.getZone(ZoneType.Hand).setCards(List.of(card));
                    for(int actor=0;actor<2;actor++)for(int i=0;i<phases.size();i++)for(int life:new int[]{2,20}){
                        var turn=actor==0?p:q;
                        p.setLife(life,null);
                        var ph=game.getPhaseHandler();
                        ph.devModeSet(phases.get(i),turn,false,7);
                        ph.setCombat(null);
                        if(i>=2&&i<=4){
                            var combat=new Combat(turn);
                            ph.setCombat(combat);
                            if(i>=3)combat.addAttacker(actor==0?unit:enemy,actor==0?q:p);
                        }
                        MyRandom.setRandom(new Random(7));
                        var answer=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                        out.printf("%s %s %d %d %d %d %d%n",name,mode,actor,i,life,answer.willingToPlay()?1:0,MyRandom.getRandom().nextInt(100));
                    }
                }
            }
        }
    }
}
