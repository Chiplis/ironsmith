// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.phase.PhaseType;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class CopyReference extends Reference {
    static String[] types={"Draw | NumCards$ 2","GainLife | LifeAmount$ 2","DealDamage | NumDmg$ 2 | ValidTgts$ Any",
        "Destroy | ValidTgts$ Creature","DestroyAll | ValidCards$ Creature","CopySpellAbility | ValidTgts$ Card | TargetType$ Spell",
        "ChangeZone | Origin$ Battlefield | Destination$ Hand | ValidTgts$ Creature"};
    static Card spell(forge.game.player.Player p, String name,int cost,int kind){
        var rules=CardRules.fromScript(List.of("Name:"+name,"ManaCost:"+cost,"Types:Instant",
            "A:SP$ "+types[kind]+" | Cost$ "+cost+" | SpellDescription$ Test.","Oracle:Test."));
        return Card.fromPaperCard(new PaperCard(rules,"TST",CardRarity.Common),p);
    }
    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        try(var out=new PrintWriter(args[1])){
            for(String mode:new String[]{"Default","Reckless","Cautious","Experimental"}){
                profile=mode;
                for(int which=0;which<2;which++)for(int kind=0;kind<types.length;kind++)for(int cost:new int[]{1,2,3,4,5,6}){
                    var entries=List.of(registered("A"),registered("B"));
                    var rules=new GameRules(GameType.Constructed);
                    var game=new Game(entries,rules,new Match(rules,entries,"Copy"));
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    var caster=which==0?p:q;
                    game.getPhaseHandler().devModeSet(PhaseType.MAIN2,caster,false,8);
                    p.getZone(ZoneType.Library).setCards(StrategyReference.creatures(p,20));
                    var unit=SearchReference.creature(q,"Foe",3,false);
                    q.getZone(ZoneType.Battlefield).setCards(List.of(unit));
                    var response=spell(p,"Reply",2,5);
                    p.getZone(ZoneType.Hand).setCards(List.of(response));
                    var sa=response.getFirstSpellAbility();
                    sa.setActivatingPlayer(p);
                    var top=spell(caster,"Spell",cost,kind).getFirstSpellAbility();
                    top.setActivatingPlayer(caster);
                    if(kind==2)top.getTargets().add(q);
                    if(kind==3||kind==6)top.getTargets().add(unit);
                    if(kind==5){
                        var first=spell(p,"First",1,0).getFirstSpellAbility();
                        first.setActivatingPlayer(p);
                        game.getStack().add(first);
                        top.getTargets().add(game.getStack().peekAbility());
                    }
                    game.getStack().add(top);
                    if(game.getStack().isEmpty())throw new AssertionError("stack "+kind);
                    for(int seed:new int[]{7,42,77,3,8}){
                        sa.resetTargets();
                        MyRandom.setRandom(new Random(seed));
                        var answer=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                        out.printf("%s %d %d %d %d %s%n",profile,which,kind,cost,seed,answer.willingToPlay()?"cast":answer.decision().name());
                    }
                }
            }
        }
    }
}
