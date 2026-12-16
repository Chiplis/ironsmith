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

public class ExchangeReference extends Reference {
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

            profile="Default";
            var entries=List.of(registered("A"),registered("B"),registered("C"));
            var rules=new GameRules(GameType.Constructed);
            var game=new Game(entries,rules,new Match(rules,entries,"Exchange"));
            var players=game.getPlayers();
            var p=players.get(0);
            var q=players.get(1);
            var r=players.get(2);
            game.getPhaseHandler().devModeSet(PhaseType.MAIN2,p,false,7);
            for(String api:List.of("ExchangeLife","ExchangeControl","ExchangePower")){
                boolean life=api.equals("ExchangeLife");
                String argsForApi=life?"Opponent":"Creature | TargetMin$ 2 | TargetMax$ 2";
                var card=Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of(
                    "Name:Trade","ManaCost:1","Types:Sorcery",
                    "A:SP$ "+api+" | Cost$ 1 | ValidTgts$ "+argsForApi+" | SpellDescription$ Exchange.",
                    "Oracle:Exchange.")),"TST",CardRarity.Common),p);
                p.getZone(ZoneType.Hand).setCards(List.of(card));
                var sa=card.getFirstSpellAbility();
                sa.setActivatingPlayer(p);
                if(life){
                    for(int x:new int[]{1,4,5,8,11,20})for(int y:new int[]{2,5,10,12,13,14,19,20})for(int z:new int[]{2,4,5,10,12,13,14,20}){
                        p.setLife(x,null);q.setLife(y,null);r.setLife(z,null);
                        sa.resetTargets();
                        MyRandom.setRandom(new Random(7));
                        boolean play=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
                        out.printf("%s %d %d %d %d%n",api,x,y,z,play?players.indexOf(sa.getTargets().getFirstTargetedPlayer()):-1);
                    }
                    continue;
                }
                var groups=List.of("-","1","2","4","5","D","T","15","42","D2","32V","1IV","23DT");
                for(String a:groups)for(String b:groups)for(String c:List.of("-","4","21","3D")){
                    var all=new ArrayList<Card>();
                    for(int i=0;i<3;i++){
                        var owner=players.get(i);
                        var army=FightReference.army(owner,List.of(a,b,c).get(i));
                        owner.getZone(ZoneType.Battlefield).setCards(army);
                        all.addAll(army);
                    }
                    sa.resetTargets();
                    MyRandom.setRandom(new Random(7));
                    boolean play=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
                    var targets=sa.getTargets().getTargetCards();
                    out.printf("%s %s %s %s %d %d%n",api,a,b,c,play?all.indexOf(targets.get(0)):-1,play?all.indexOf(targets.get(1)):-1);
                }
            }
        }
    }
}
