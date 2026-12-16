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

public class RelationsReference extends Reference {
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

            var random=new Random(8);
            String[] keys={"","Flying","First Strike","Deathtouch","Vigilance","Double Strike","Trample","Lifelink","Defender"};
            for(int team=0;team<2;team++)for(int i=0;i<128;i++){
                var entries=List.of(registered("A"),registered("B"),registered("C"),registered("D"));
                if(team==1)for(int n=0;n<4;n++)entries.get(n).setTeamNumber(n/2);
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Relationships"));
                var players=game.getPlayers();
                int seat=i%4;
                var p=players.get(seat);
                var source=TrickReference.creature(p,2,"");
                var candidates=new ArrayList<Card>();
                var codes=new ArrayList<String>();
                for(int j=0;j<=i%6;j++){
                    int code=random.nextInt(6*keys.length);
                    var c=TrickReference.creature(p,1+code%6,keys[code/6]);
                    candidates.add(c);
                    codes.add(Integer.toString(code));
                }
                var all=new ArrayList<Card>(candidates);
                all.add(source);
                p.getZone(ZoneType.Battlefield).setCards(all);
                var sa=forge.game.ability.AbilityFactory.getAbility("DB$ Bond | SpellDescription$ Pair.",source);
                sa.setActivatingPlayer(p);
                var partner=new forge.ai.ability.BondAi().chooseSingleEntity(p,sa,candidates,true,p,Map.of());
                var group=forge.game.ability.AbilityFactory.getAbility("SP$ AssignGroup | Cost$ 3 | AILogic$ FriendOrFoe | SpellDescription$ Group.",source);
                group.setActivatingPlayer(p);
                var sides=new StringBuilder();
                for(var q:players){
                    var choice=new forge.ai.ability.AssignGroupAi().chooseSingleSpellAbility(p,group,List.of(sa,group),Map.of("Affected",q));
                    sides.append(choice==sa?"1":"0");
                }
                out.printf("%d %d %s %d %s%n",team,seat,sides,candidates.indexOf(partner),String.join(" ",codes));
            }
        }
    }
}
