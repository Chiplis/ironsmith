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

public class ResponseReference extends Reference {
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

            var spells=List.of("ChangeZone | Origin$ Battlefield | Destination$ Hand | ValidTgts$ Creature",
                "ChangeZone | Origin$ Battlefield | Destination$ Exile | ValidTgts$ Creature",
                "GainLife | Defined$ You | LifeAmount$ 4");
            var phases=List.of(PhaseType.COMBAT_BEGIN,PhaseType.COMBAT_DECLARE_ATTACKERS,PhaseType.COMBAT_DECLARE_BLOCKERS,
                PhaseType.COMBAT_END,PhaseType.END_OF_TURN);
            for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                for(int stage=0;stage<phases.size();stage++)for(boolean own:List.of(false,true))
                for(int life:new int[]{4,7,15})for(int n=1;n<=5;n++)for(int seed:new int[]{7,4096}){
                    var entries=List.of(registered("A"),registered("B"));
                    var rules=new GameRules(GameType.Constructed);
                    var game=new Game(entries,rules,new Match(rules,entries,"Response"));
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    var active=own?p:q;
                    var ph=game.getPhaseHandler();
                    ph.devModeSet(phases.get(stage),active,false,7);
                    p.setLife(life,null);
                    var a=TrickReference.creature(p,3,"");
                    var b=TrickReference.creature(q,n,"");
                    p.getZone(ZoneType.Battlefield).setCards(List.of(a));
                    q.getZone(ZoneType.Battlefield).setCards(List.of(b));
                    a.setSickness(false);
                    b.setSickness(false);
                    if(stage<4){
                        var combat=new Combat(active);
                        ph.setCombat(combat);
                        if(stage>0){
                            var attacker=own?a:b;
                            combat.addAttacker(attacker,own?q:p);
                            if(stage==2)combat.addBlocker(attacker,own?b:a);
                            combat.setBlocked(attacker,stage==2);
                        }
                    }
                    for(int action=0;action<spells.size();action++){
                        var lines=List.of("Name:Response","ManaCost:2","Types:Instant",
                            "A:SP$ "+spells.get(action)+" | Cost$ 2 | SpellDescription$ Probe.","Oracle:Probe.");
                        var card=Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),p);
                        p.getZone(ZoneType.Hand).setCards(List.of(card));
                        var sa=card.getSpellAbilities().get(0);
                        sa.setActivatingPlayer(p);
                        MyRandom.setRandom(new Random(seed));
                        boolean play=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
                        String result=!play?"-":sa.getTargetCard()==a?"ally":sa.getTargetCard()==b?"foe":"cast";
                        out.printf("%s %d %d %d %d %d %d %s %d%n",mode,stage,own?1:0,life,n,seed,action,result,MyRandom.getRandom().nextInt(100));
                    }
                }
            }
        }
    }
}
