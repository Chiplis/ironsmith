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

public class EquipReference extends Reference {
    static Card equipment(Player p) {
        var rules=CardRules.fromScript(List.of("Name:Blade","ManaCost:1","Types:Artifact Equipment",
            "K:Equip:1","S:Mode$ Continuous | Affected$ Creature.EquippedBy | AddPower$ 1 | AddToughness$ 1 | Description$ Equipped creature gets +1/+1.","Oracle:Equip."));
        return Card.fromPaperCard(new PaperCard(rules,"TST",CardRarity.Common),p);
    }
    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ARTIFACT_TYPES.add("Equipment");
        CardType.Constant.BASIC_TYPES.add("Forest");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        try(var out=new PrintWriter(args[1])){
            for(String name:List.of("Default","Cautious","Reckless","Experimental")){
                profile=name;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Equipment"));
                var p=game.getPlayers().get(0);
                game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,7);
                for(int a=1;a<=5;a++)for(int b=1;b<=6;b++)for(int setup=0;setup<5;setup++){
                    var host=equipment(p);
                    var x=CurveReference.card(p,a);
                    var y=setup==4 ? Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of(
                        "Name:Peer","ManaCost:"+a,"Types:Creature","PT:"+b+"/"+b,"Oracle:Peer.")),
                        "TST",CardRarity.Common),p) : CurveReference.card(p,b);
                    p.getZone(ZoneType.Battlefield).setCards(List.of(host,x,y,LandReference.land(p,4)));
                    var sa=host.getSpellAbilities().stream().filter(z->z.getApi()==forge.game.ability.ApiType.Attach).findFirst().orElseThrow();
                    sa.setActivatingPlayer(p);
                    if(setup==1)x.setTapped(true);
                    if(setup==2)y.setSickness(true);
                    if(setup>=3)host.attachToEntity(x,sa);
                    game.getAction().checkStaticAbilities();
                    for(int phase=1;phase<=2;phase++){
                        game.getPhaseHandler().devModeSet(phase==1?PhaseType.MAIN1:PhaseType.MAIN2,p,false,7);
                        for(int moved=0;moved<=(setup>=3?1:0);moved++){
                            AiCardMemory.clearMemorySet(p,AiCardMemory.MemorySet.ATTACHED_THIS_TURN);
                            if(moved==1)AiCardMemory.rememberCard(p,host,AiCardMemory.MemorySet.ATTACHED_THIS_TURN);
                            sa.resetTargets();
                            MyRandom.setRandom(new Random(7));
                            var answer=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                            String target=answer.willingToPlay()?(sa.getTargetCard()==x?"A":"B"):"-";
                            out.printf("%s %d %d %d %d %d %d %s%n",name,a,b,setup,phase,moved,x.getNetPower(),target);
                        }
                    }
                    if(setup>=3)host.unattachFromEntity(x);
                }
            }
        }
    }
}
