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

public class MagnetReference extends Reference {
    static class Probe extends forge.ai.ability.ChangeTargetsAi {
        boolean accept(Player p,forge.game.spellability.SpellAbility sa){return checkApiLogic(p,sa).willingToPlay();}
    }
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

            String redirect="AB$ ChangeTargets | Cost$ UP | TargetType$ Spell,Activated,Triggered | ValidTgts$ Card,Emblem | DefinedMagnet$ Self | ChangeSingleTarget$ True | SpellDescription$ Redirect.";
            var ai=new Probe();
            CardType.Constant.BASIC_TYPES.add("Island");
            for(int team=0;team<2;team++)for(int caster=0;caster<4;caster++)
            for(int kind=0;kind<4;kind++)for(int target=0;target<(kind<2?10:6);target++)for(int mana=0;mana<2;mana++){
                var entries=List.of(registered("A"),registered("B"),registered("C"),registered("D"));
                if(team==1)for(int n=0;n<4;n++)entries.get(n).setTeamNumber(n/2);
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Redirection"));
                var players=game.getPlayers();
                var p=players.get(0);
                var q=players.get(caster);
                game.getPhaseHandler().devModeSet(PhaseType.MAIN1,q,false,5);
                var source=TrickReference.creature(p,4,"");
                var same=TrickReference.creature(p,4,"");
                var creatures=new ArrayList<Card>();
                for(int i=0;i<4;i++){
                    var owner=players.get(i);
                    var unit=TrickReference.creature(owner,3,"");
                    unit.setName("Other");
                    creatures.add(unit);
                    var board=new ArrayList<Card>();
                    board.add(unit);
                    if(i==0){
                        board.add(source); board.add(same);
                        if(mana==1)board.add(LandReference.land(p,1));
                    }
                    owner.getZone(ZoneType.Battlefield).setCards(board);
                }
                creatures.add(source);creatures.add(same);
                var action=forge.game.ability.AbilityFactory.getAbility(redirect,source);
                action.setActivatingPlayer(p);
                var spell=fixture(q,false,0,0,"");
                spell.setType(CardType.parse("Instant",false));
                var damage=kind<2?"DealDamage | NumDmg$ "+(kind+2)+" | ValidTgts$ Any":
                    kind==2?"Pump | NumAtt$ +3 | NumDef$ +3 | ValidTgts$ Creature":"Destroy | ValidTgts$ Creature";
                var sa=forge.game.ability.AbilityFactory.getAbility("SP$ "+damage+" | Cost$ 1 | SpellDescription$ Effect.",spell);
                sa.setActivatingPlayer(q);
                if(target<6)sa.getTargets().add(creatures.get(target));
                else sa.getTargets().add(players.get(target-6));
                game.getStack().add(sa);
                MyRandom.setRandom(new Random(7));
                boolean willing=ai.accept(p,action);
                out.printf("%d %d %d %d %d %d%n",team,caster,kind,target,mana,willing?1:0);
            }
        }
    }
}
