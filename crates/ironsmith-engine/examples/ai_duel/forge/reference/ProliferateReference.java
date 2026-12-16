// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.card.CounterEnumType;
import forge.game.combat.Combat;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class ProliferateReference extends Reference {
    static Card entity(Player p,int type){
        String line=type==0?"Types:Creature":type==1?"Types:Artifact":"Types:Planeswalker";
        var lines=new ArrayList<>(List.of("Name:Unit"+type,"ManaCost:3",line,"Oracle:Unit."));
        if(type==0)lines.add("PT:4/4");
        if(type==2)lines.add("Loyalty:3");
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),p);
    }
    static void counters(GameEntity c,String codes){
        for(String code:codes.split(",")){
            String[] parts=code.split(":");
            c.setCounters(CounterEnumType.valueOf(parts[0]),parts.length==1?1:Integer.parseInt(parts[1]));
        }
    }
    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.BASIC_TYPES.add("Forest");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        try(var out=new PrintWriter(args[1])){
            for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Proliferate"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                game.getPhaseHandler().devModeSet(PhaseType.MAIN2,p,false,7);
                for(int owner=0;owner<2;owner++)for(int type=0;type<4;type++){
                    var who=owner==0?p:q;
                    var sets=type==3?List.of("POISON:1","POISON:9","ENERGY","EXPERIENCE","ENERGY,POISON:1","EXPERIENCE,POISON:5","ENERGY,POISON:6","RAD"):
                        List.of("P1P1","M1M1","STUN","CHARGE","AGE","DOOM","FINALITY","P1P1,STUN","M1M1,CHARGE","STUN,CHARGE","SHIELD","LOYALTY");
                    for(String code:sets){
                        p.setCounters(new HashMap<>());
                        q.setCounters(new HashMap<>());
                        p.getZone(ZoneType.Battlefield).setCards(List.of());
                        q.getZone(ZoneType.Battlefield).setCards(List.of());
                        GameEntity target=who;
                        if(type!=3){
                            var c=entity(who,type);
                            who.getZone(ZoneType.Battlefield).setCards(List.of(c));
                            target=c;
                        }
                        counters(target,code);
                        var source=entity(p,1);
                        var field=new ArrayList<Card>(p.getCardsIn(ZoneType.Battlefield));
                        field.add(source);
                        for(int i=0;i<4;i++)field.add(LandReference.land(p,4));
                        p.getZone(ZoneType.Battlefield).setCards(field);
                        for(int cost:new int[]{0,1,2,3,4}){
                            var sa=forge.game.ability.AbilityFactory.getAbility("AB$ Proliferate | Cost$ "+cost+" | SpellDescription$ Proliferate.",source);
                            sa.setActivatingPlayer(p);
                            MyRandom.setRandom(new Random(7));
                            var handler=SpellApiToAi.Converter.get(sa);
                            var result=handler.canPlayWithSubs(p,sa);
                            boolean cast=result.willingToPlay();
                            boolean pick=handler.chooseSingleEntity(p,sa,List.of(target),true,null,Map.of())!=null;
                            out.printf("%s %d %d %s %d %d %d%n",mode,owner,type,code,cost,cast?1:0,pick?1:0);
                        }
                    }
                }
            }
        }
    }
}
