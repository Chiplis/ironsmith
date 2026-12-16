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

public class PlanarReference extends Reference {
    // Distinct parameter sets used by the pinned planar cards.
    static final String[] policies={
        "",
        "Mode$ Always",
        "Mode$ Always | CardsInGraveyardGE$ 1",
        "Mode$ Always | CardsInHandGE$ 2",
        "Mode$ Always | HasColorCreatureInPlay$ GWU",
        "Mode$ Always | HasColorCreatureInPlay$ RGW",
        "Mode$ Always | HasColorInGraveyard$ U",
        "Mode$ Always | HasCreatureInPlay$ True",
        "Mode$ Always | HasCreatureInPlay$ True | RollInMain1$ True",
        "Mode$ Always | LowPriority$ True",
        "Mode$ Always | LowPriority$ True | CardsInHandLE$ 2",
        "Mode$ Always | LowPriority$ True | MaxRollsPerTurn$ 9",
        "Mode$ Always | MinTurn$ 1 | RollInMain1$ True",
        "Mode$ Always | MinTurn$ 3",
        "Mode$ Always | MinTurn$ 3 | LowPriority$ True | MaxRollsPerTurn$ 9",
        "Mode$ Always | MinTurn$ 3 | RollInMain1$ True",
        "Mode$ Always | OppHasCreatureInPlay$ True",
        "Mode$ Always | OppHasCreatureInPlay$ True | RollInMain1$ True",
        "Mode$ Always | RollInMain1$ True",
        "Mode$ Always | RollInMain1$ True | HasCreatureInPlay$ True",
        "Mode$ Always | RollInMain1$ True | MaxRollsPerTurn$ 9",
        "Mode$ Random",
        "Mode$ Random | Chance$ 20",
        "Mode$ Random | Chance$ 30",
        "Mode$ Random | MinTurn$ 5"
    };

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

            var random=new Random(165);
            for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                for(int i=0;i<64;i++){
                    var entries=List.of(registered("A"),registered("B"));
                    var rules=new GameRules(GameType.Constructed);
                    var game=new Game(entries,rules,new Match(rules,entries,"Plane"));
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    int hand=random.nextInt(5),color=i%5,grave=(i/5)%3,opp=random.nextInt(2);
                    var cards=new ArrayList<Card>();
                    for(int n=0;n<hand;n++)cards.add(fixture(p,false,1,1,""));
                    p.getZone(ZoneType.Hand).setCards(cards);
                    if(color>0){
                        var c=fixture(p,false,2,2,"");
                        c.setColor(new String[]{"","W","U","B","R"}[color]);
                        p.getZone(ZoneType.Battlefield).setCards(List.of(c));
                    }
                    if(opp==1)q.getZone(ZoneType.Battlefield).setCards(List.of(fixture(q,false,2,2,"")));
                    if(grave>0){
                        var c=fixture(p,false,2,2,"");
                        c.setColor(grave==1?"U":"B");
                        p.getZone(ZoneType.Graveyard).setCards(List.of(c));
                    }
                    int phase=random.nextInt(2)+1;
                    int turn=1+random.nextInt(8);
                    int rolls=new int[]{0,0,0,0,1,3,8,9}[random.nextInt(8)];
                    var phases=game.getPhaseHandler();
                    phases.devModeSet(phase==1?PhaseType.MAIN1:PhaseType.MAIN2,p,false,turn);
                    for(int r=0;r<rolls;r++)phases.incPlanarDiceSpecialActionThisTurn();
                    var plane=fixture(p,false,0,0,"");
                    game.setActivePlanes(List.of(plane));
                    var sa=forge.game.ability.AbilityFactory.getAbility("AB$ RollPlanarDice | Cost$ 0 | SpellDescription$ Roll.",plane);
                    sa.setActivatingPlayer(p);
                    for(int k=0;k<policies.length;k++){
                        if(k>0)plane.setSVar("AIRollPlanarDieParams",policies[k]);
                        int seed=random.nextInt(1000000);
                        MyRandom.setRandom(new Random(seed));
                        var result=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                        out.printf("%s %d %d %d %d %d %d %d %d %d %d %d%n",mode,k,hand,color,grave,opp,phase,turn,rolls,seed,
                            result.willingToPlay()?1:0,MyRandom.getRandom().nextInt(100));
                    }
                }
            }
        }
    }
}
