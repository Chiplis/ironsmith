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

public class DefendReference extends Reference {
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

            var entries=List.of(registered("A"),registered("B"));
            var rules=new GameRules(GameType.Constructed);
            var game=new Game(entries,rules,new Match(rules,entries,"Payment"));
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            game.getPhaseHandler().devModeSet(PhaseType.COMBAT_DECLARE_ATTACKERS,p,false,5);
            var rng=new Random(56);
            var brain=(PlayerControllerAi)p.getController();
            var spell=fixture(p,false,1,1,"");
            var sa=forge.game.ability.AbilityFactory.getAbility("SP$ Draw | Defined$ You | Cost$ 2 U | NumCards$ 1 | SpellDescription$ Probe.",spell);
            sa.setActivatingPlayer(p);
            var mana=forge.card.mana.ManaCost.get(9);
            for(int phase=0;phase<4;phase++)
            for(int n=1;n<=4;n++)for(int power=1;power<=4;power++)
            for(int size=1;size<=4;size++)for(int k=0;k<4;k++)for(int life:new int[]{2,20}){
                var board=new forge.game.card.CardCollection();
                var enemy=fixture(q,false,power,power,k==1?"Flying":"");
                enemy.setSickness(false);
                for(int j=0;j<n;j++){
                    var c=fixture(p,false,size+j,size+j,k==2?"Deathtouch":k==3?"First Strike":"");
                    c.setSickness(false);
                    board.add(c);
                }
                p.setLife(life,null);
                var ph=game.getPhaseHandler();
                ph.setCombat(null);
                ph.devModeSet(List.of(PhaseType.MAIN2,PhaseType.MAIN1,PhaseType.COMBAT_DECLARE_ATTACKERS,
                    PhaseType.COMBAT_DECLARE_BLOCKERS).get(phase),phase==0?p:q,false,5);
                p.getZone(ZoneType.Battlefield).setCards(board);
                q.getZone(ZoneType.Battlefield).setCards(List.of(enemy));
                if(phase>=2){
                    var combat=new Combat(q);
                    ph.setCombat(combat);
                    combat.addAttacker(enemy,p);
                }
                MyRandom.setRandom(new Random(7));
                var pay=brain.chooseCardsForConvokeOrImprovise(sa,mana,board,false,true,null);
                out.printf("%d %d %d %d %d %d ",phase,n,power,size,k,life);
                if(pay.isEmpty())out.print("-");
                for(var c:board)if(pay.containsKey(c))out.print(board.indexOf(c));
                out.println();
            }
        }
    }
}
