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

public class TrickReference extends Reference {
    // CardCopyService.copyCard(false) returns a Card. GameEntity.equals
    // checks the concrete class as well as the id, so an anonymous test
    // subclass would leave the original attacker available as a blocker.
    static Card creature(Player owner,int power,String keyword) {
        var lines=new ArrayList<>(List.of("Name:Probe","ManaCost:3","Types:Creature",
                "PT:"+power+"/"+power,"Oracle:"+(keyword.isEmpty()?"Probe.":keyword)));
        if(!keyword.isEmpty())lines.add("K:"+keyword);
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),owner);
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

            var cardRules=CardRules.fromScript(List.of("Name:Growth","ManaCost:G","Types:Instant","A:SP$ Pump | ValidTgts$ Creature | NumAtt$ +3 | NumDef$ +3 | SpellDescription$ Target creature gets +3/+3 until end of turn.","Oracle:Target creature gets +3/+3 until end of turn."));
            var paper=new PaperCard(cardRules,"TST",CardRarity.Common);
            String[] keywords={"","First Strike","Deathtouch","Trample","Double Strike","Indestructible"};
            for(String mode:List.of("Default","Cautious","Experimental","Reckless")){
                profile=mode;
                for(int life:new int[]{4,10,20})for(int n=0;n<=7;n++)
                for(int key=0;key<keywords.length;key++)for(int stage=0;stage<=4;stage++){
                    if(n==0&&stage>=3)continue;
                    for(int seed:new int[]{7,4096}){
                        var entries=List.of(registered("A"),registered("B"));
                        var rules=new GameRules(GameType.Constructed);
                        var game=new Game(entries,rules,new Match(rules,entries,"Growth"));
                        var p=game.getPlayers().get(0);
                        var q=game.getPlayers().get(1);
                        var ph=game.getPhaseHandler();
                        boolean own=stage!=4;
                        var turn=own?p:q;
                        ph.devModeSet(stage==0?PhaseType.MAIN1:stage==1?PhaseType.COMBAT_BEGIN:PhaseType.COMBAT_DECLARE_BLOCKERS,turn,false,7);
                        q.setLife(life,null);
                        var buff=Card.fromPaperCard(paper,p);
                        p.getZone(ZoneType.Hand).setCards(List.of(buff));
                        var sa=buff.getSpellAbilities().stream().filter(a->a.getApi()==forge.game.ability.ApiType.Pump).findFirst().get();
                        sa.setActivatingPlayer(p);
                        var unit=creature(p,2,keywords[key]);
                        var enemy=creature(q,n,"");
                        p.getZone(ZoneType.Battlefield).setCards(List.of(LandReference.land(p,4),LandReference.land(p,4),unit));
                        if(n>0)q.getZone(ZoneType.Battlefield).setCards(List.of(enemy));
                        unit.setSickness(false);
                        enemy.setSickness(false);
                        if(stage>=1){
                            var combat=new Combat(turn);
                            ph.setCombat(combat);
                            var attacker=own?unit:enemy;
                            if(stage>=2)combat.addAttacker(attacker,own?q:p);
                            if(stage>=3){
                                combat.addBlocker(attacker,own?enemy:unit);
                                combat.setBlocked(attacker,true);
                            }
                        }
                        var ai=SpellApiToAi.Converter.get(sa);
                        MyRandom.setRandom(new Random(seed));
                        var decision=ai.canPlayWithSubs(p,sa);
                        boolean held=!AiCardMemory.isMemorySetEmpty(p,AiCardMemory.MemorySet.HELD_MANA_SOURCES_FOR_DECLBLK);
                        boolean attack=AiCardMemory.isRememberedCard(p,unit,AiCardMemory.MemorySet.MANDATORY_ATTACKERS);
                        if(attack!=AiCardMemory.isRememberedCard(p,unit,AiCardMemory.MemorySet.TRICK_ATTACKERS))throw new AssertionError();
                        if(decision.willingToPlay()&&!sa.getTargets().contains(unit))throw new AssertionError();
                        out.printf("%s %d %d %d %d %d %d %d %d%n",mode,life,n,key,stage,seed,held?1:0,attack?1:0,decision.willingToPlay()?1:0);
                    }
                }
            }
        }
    }
}
