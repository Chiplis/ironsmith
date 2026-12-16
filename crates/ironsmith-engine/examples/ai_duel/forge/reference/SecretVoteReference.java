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

public class SecretVoteReference extends Reference {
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

            for(int n=2;n<=6;n++){
                var players=new ArrayList<forge.game.player.RegisteredPlayer>();
                for(int i=0;i<n;i++)players.add(registered("P"+i));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(players,rules,new Match(rules,players,"Secret votes"));
                var p=game.getPlayers().get(0);
                var host=fixture(p,false,2,2,"");
                for(boolean other:new boolean[]{false,true}){
                    var sa=forge.game.ability.AbilityFactory.getAbility("SP$ Vote | Cost$ 2 | Defined$ Player | VotePlayer$ "+(other?"Other":"Player")+" | Secretly$ True | SpellDescription$ Vote",host);
                    sa.setActivatingPlayer(p);
                    for(int i=0;i<n;i++)for(int seed:new int[]{1,7,42,256,4096,70,3321}){
                        var voter=game.getPlayers().get(i);
                        var candidates=new ArrayList<Object>(game.getPlayers());
                        if(other)candidates.remove(voter);
                        var votes=com.google.common.collect.ArrayListMultimap.<Object,Player>create();
                        MyRandom.setRandom(new Random(seed));
                        Object pick=voter.getController().vote(sa,"",candidates,votes,voter,false);
                        out.printf("%d %d %d %d %d%n",n,i,other?1:0,seed,candidates.indexOf(pick));
                    }
                }
            }
        }
    }
}
