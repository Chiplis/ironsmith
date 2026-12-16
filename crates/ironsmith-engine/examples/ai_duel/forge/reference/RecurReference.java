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

public class RecurReference extends Reference {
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

            for(String name:List.of("Default","Cautious","Reckless","Experimental")){
                profile=name;
                var seats=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(seats,rules,new Match(rules,seats,"Blocks"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                game.getPhaseHandler().devModeSet(PhaseType.COMBAT_DECLARE_BLOCKERS,p,false,5);
                var cards=new ArrayList<PaperCard>();
                for(String keyword:List.of("","Embalm:3 W","Eternalize:4 W W")){
                    var lines=new ArrayList<>(List.of("Name:Probe","ManaCost:2 W","Types:Creature","PT:2/2","Oracle:"));
                    if(!keyword.isEmpty())lines.add("K:"+keyword);
                    cards.add(new PaperCard(CardRules.fromScript(lines),"???",CardRarity.Common));
                }
                for(int i=0;i<3;i++)for(int j=0;j<3;j++)for(int life:new int[]{7,13,20}){
                    q.setLife(life,null);
                    var a=Card.fromPaperCard(cards.get(i),p);
                    var b=Card.fromPaperCard(cards.get(j),q);
                    a.setSickness(false);
                    p.getZone(ZoneType.Battlefield).setCards(List.of(a));
                    q.getZone(ZoneType.Battlefield).setCards(List.of(b));
                    if(i==1&&!a.hasKeyword(forge.game.keyword.Keyword.EMBALM))throw new AssertionError();
                    if(i==2&&!a.hasKeyword(forge.game.keyword.Keyword.ETERNALIZE))throw new AssertionError();
                    out.printf("%s %d %d %d %d %d ",name,i,j,life,ComputerUtilCard.evaluateCreature(a),ComputerUtilCard.evaluateCreature(b));
                    for(int seed=0;seed<80;seed++){
                        MyRandom.setRandom(new Random(seed));
                        var combat=new Combat(p);
                        game.getPhaseHandler().setCombat(combat);
                        combat.addAttacker(a,q);
                        q.getController().declareBlockers(q,combat);
                        out.print(combat.getBlockers(a).isEmpty()?"0":"1");
                    }
                    out.println();
                }
            }
        }
    }
}
