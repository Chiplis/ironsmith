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

public class AuraReference extends Reference {
    static Card aura(Player p){
        var rules=CardRules.fromScript(List.of("Name:Gift","ManaCost:1 G","Types:Enchantment Aura","K:Flash","K:Enchant:Creature","SVar:AttachAILogic:Pump",
        "S:Mode$ Continuous | Affected$ Creature.EnchantedBy | AddPower$ 2 | AddToughness$ 2 | Description$ Enchanted creature gets +2/+2.",
        "Oracle:Enchant creature."));
        return Card.fromPaperCard(new PaperCard(rules,"TST",CardRarity.Common),p);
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
            for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                for(int phase=0;phase<14;phase++){
                    var entries=List.of(registered("A"),registered("B"));
                    var rules=new GameRules(GameType.Constructed);
                    var game=new Game(entries,rules,new Match(rules,entries,"Aura"));
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    var host=aura(p);
                    var unit=CurveReference.card(p,2);
                    var other=CurveReference.card(q,phase==7?4:phase==8?5:1);
                    if(phase==9)other=fixture(q,false,1,1,"Deathtouch");
                    p.getZone(ZoneType.Hand).setCards(List.of(host));
                    p.getZone(ZoneType.Battlefield).setCards(List.of(unit,LandReference.land(p,4),LandReference.land(p,4)));
                    q.getZone(ZoneType.Battlefield).setCards(List.of(other));
                    var sa=host.getSpellAbilities().stream().filter(x->x.getApi()==forge.game.ability.ApiType.Attach).findFirst().orElseThrow();
                    sa.setActivatingPlayer(p);
                    var step=phase==3?PhaseType.END_OF_TURN:phase==4?PhaseType.COMBAT_DECLARE_ATTACKERS:
                        (phase>=5&&phase<=10)?PhaseType.COMBAT_DECLARE_BLOCKERS:phase==1?PhaseType.MAIN2:PhaseType.MAIN1;
                    boolean own=phase<2||(phase>=4&&phase<10);
                    game.getPhaseHandler().devModeSet(step,own?p:q,false,7);
                    if(phase>=4 && phase<=10){
                        var combat=new Combat(own?p:q);
                        game.getPhaseHandler().setCombat(combat);
                        var attacker=own?unit:other;
                        combat.addAttacker(attacker,own?q:p);
                        if(phase>=6){
                            combat.addBlocker(attacker,own?other:unit);
                            combat.setBlocked(attacker,true);
                        }
                    }
                    if(phase>=11){
                        var spell=fixture(q,false,0,0,"");
                        spell.setType(CardType.parse("Instant",false));
                        var burn=forge.game.ability.AbilityFactory.getAbility("SP$ DealDamage | ValidTgts$ Creature | NumDmg$ "+(phase==12?4:2)+" | Cost$ R | SpellDescription$ Test",spell);
                        burn.setActivatingPlayer(q);
                        burn.getTargets().add(phase==13?other:unit);
                        game.getStack().add(burn);
                    }
                    for(int seed:new int[]{18,76,22,33,88,13,225,209,213,73}){
                        sa.resetTargets();
                        MyRandom.setRandom(new Random(seed));
                        var result=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                        if(result.willingToPlay()&&sa.getTargetCard()!=unit)throw new AssertionError(sa);
                        out.printf("%s %d %d %s%n",mode,phase,seed,result.willingToPlay()?"cast":result.decision().name());
                    }
                }
            }
        }
    }
}
