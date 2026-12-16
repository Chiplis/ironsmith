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

public class AttributeReference extends Reference {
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

            var rng=new Random(65);
            String[] keys={"","Flying","Menace","Vigilance","Defender"};
            for(int i=0;i<576;i++){
                int team=(i/8)%2;
                var entries=List.of(registered("A"),registered("B"),registered("C"),registered("D"));
                if(team==1)for(int j=0;j<4;j++)entries.get(j).setTeamNumber(j/2);
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Attributes"));
                var players=game.getPlayers();
                var p=players.get(i%4);
                var phase=game.getPhaseHandler();
                phase.devModeSet(PhaseType.MAIN1,p,false,5);
                var all=new ArrayList<Card>();
                var codes=new ArrayList<String>();
                var host=TrickReference.creature(p,2,"");
                p.getZone(ZoneType.Hand).setCards(List.of(host));
                for(int j=0;j<4;j++){
                    var q=players.get(j);
                    if(j==i/16%4)q.setLife((i/64)%3+7,null);
                    var field=new ArrayList<Card>();
                    for(int k=0;k<rng.nextInt(4);k++){
                        int code=rng.nextInt(30);
                        var card=TrickReference.creature(q,code%6+1,keys[code/6]);
                        field.add(card);
                        codes.add(Integer.toString(code+30*j));
                    }
                    all.addAll(field);
                    q.getZone(ZoneType.Battlefield).setCards(field);
                }
                var suspect=forge.game.ability.AbilityFactory.getAbility("SP$ AlterAttribute | Cost$ 1 | Attributes$ Suspect | ValidTgts$ Creature | SpellDescription$ Suspect target creature.",host);
                suspect.setActivatingPlayer(p);
                boolean will=SpellApiToAi.Converter.get(suspect).canPlayWithSubs(p,suspect).willingToPlay();
                var skip=forge.game.ability.AbilityFactory.getAbility("SP$ SkipPhase | Cost$ 1 | ValidTgts$ Player | Phase$ Combat | SpellDescription$ Skip.",host);
                skip.setActivatingPlayer(p);
                MyRandom.setRandom(new Random(i+7));
                if(!SpellApiToAi.Converter.get(skip).canPlayWithSubs(p,skip).willingToPlay())throw new AssertionError();
                out.printf("target %d %d %d %d %d %d %d %d %s%n",i,i%4,team,i/16%4,(i/64)%3+7,
                    will?all.indexOf(suspect.getTargets().getFirstTargetedCard()):-1,
                    players.indexOf(skip.getTargets().getFirstTargetedPlayer()),MyRandom.getRandom().nextInt(100),String.join(" ",codes));
            }
            for(int i=0;i<128;i++){
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Saddle"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                game.getPhaseHandler().devModeSet((i&1)==0?PhaseType.MAIN1:PhaseType.MAIN2,(i&2)==0?p:q,false,6);
                var unit=TrickReference.creature(p,3,(i&4)==0?"":"Defender");
                p.getZone(ZoneType.Battlefield).setCards(List.of(unit));
                unit.setTapped((i&8)!=0);
                unit.setSickness((i&16)!=0);
                unit.setSaddled((i&32)!=0);
                unit.setSolved((i&64)!=0);
                var answer=new ArrayList<String>();
                for(String attr:List.of("Saddle","Solve","Suspect","Suspect | Activate$ False")){
                    var sa=forge.game.ability.AbilityFactory.getAbility("AB$ AlterAttribute | Cost$ 0 | Defined$ Self | Attributes$ "+attr+" | SpellDescription$ Test.",unit);
                    sa.setActivatingPlayer(p);
                    answer.add(SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay()?"1":"0");
                }
                out.printf("self %d %s%n",i,String.join(" ",answer));
            }
        }
    }
}
