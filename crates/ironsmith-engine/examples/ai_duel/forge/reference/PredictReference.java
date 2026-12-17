// SPDX-License-Identifier: GPL-3.0-or-later
// ComputerUtilCombat bonus, shield and destruction predictions for single
// blocks, lifeInDanger with life floors and halved poison, and seeded block
// declarations that depend on them.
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
import java.nio.file.*;
import java.util.*;

public class PredictReference extends Reference {
    static String res;
    static final Map<String,List<String>> scripts=new HashMap<>();
    static void generic(String name,String cost,String pt,String... extra){
        var lines=new ArrayList<>(List.of("Name:"+name,"ManaCost:"+cost,"Types:Creature Beast","PT:"+pt));
        lines.addAll(List.of(extra));
        lines.add("Oracle:");
        scripts.put(name,lines);
    }
    static void real(String name,String file)throws Exception{
        scripts.put(name,Files.readAllLines(Path.of(res,"cardsfolder",file.substring(0,1),file)));
    }
    static final List<Card[]> pending=new ArrayList<>();
    static Card make(Player p,String name){
        if(name.equals("Godsend Bear")){
            var c=make(p,"Bear");
            pending.add(new Card[]{make(p,"Godsend"),c});
            return c;
        }
        if(name.equals("Shielded Bear")){
            var c=make(p,"Bear");
            c.incShieldCount();
            return c;
        }
        var c=Card.fromPaperCard(new PaperCard(CardRules.fromScript(scripts.get(name)),"TST",CardRarity.Common),p);
        c.setSickness(false);
        return c;
    }
    static final int[][] MANA={{0,0},{1,0},{0,1},{1,1},{4,1}};
    static List<Card> lands(Player p,int k){
        var out=new ArrayList<Card>();
        for(int i=0;i<MANA[k][0];i++)out.add(LandReference.land(p,3));
        for(int i=0;i<MANA[k][1];i++)out.add(LandReference.land(p,4));
        return out;
    }
    static Game game(){
        var entries=List.of(registered("A"),registered("B"));
        var rules=new GameRules(GameType.Constructed);
        var game=new Game(entries,rules,new Match(rules,entries,"Predict"));
        game.setAge(GameStage.Play);
        game.getPhaseHandler().devModeSet(PhaseType.COMBAT_DECLARE_BLOCKERS,game.getPlayers().get(0),false,7);
        return game;
    }
    static void field(Player p,List<Card> cards,int k){
        var all=new ArrayList<>(cards);
        all.addAll(lands(p,k));
        var attach=new ArrayList<Card[]>();
        for(var pair:pending)if(pair[0].getController()==p){all.add(pair[0]);attach.add(pair);}
        pending.removeAll(attach);
        p.getZone(ZoneType.Battlefield).setCards(all);
        for(var pair:attach)pair[0].attachToEntity(pair[1],null,true);
        if(!attach.isEmpty())p.getGame().getAction().checkStaticAbilities();
    }
    static int b(boolean v){return v?1:0;}

    public static void main(String[] args)throws Exception{
        res=args[0];
        Localizer.getInstance().initialize("en-US",res+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.BASIC_TYPES.add("Mountain");
        CardType.Constant.BASIC_TYPES.add("Forest");
        AiProfileUtil.loadAllProfiles(res+"/ai/");
        var empty=Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        generic("Bear","1 G","2/2");
        generic("Ogre","2 R","3/3");
        generic("Big","4 G","5/5");
        generic("Archer","2 G","2/6","K:Reach");
        generic("Bushido Bear","1 W","2/2","K:Bushido:1");
        generic("Flanking Bear","1 W","2/2","K:Flanking");
        generic("Infect","1 B","1/1","K:Infect");
        generic("Infect Bear","1 B","2/2","K:Infect");
        generic("Sprout","G","0/1");
        real("Frost Giant","frost_giant.txt");
        real("Shivan Dragon","shivan_dragon.txt");
        real("River Boa","river_boa.txt");
        real("Sylvan Basilisk","sylvan_basilisk.txt");
        real("Elven Warhounds","elven_warhounds.txt");
        real("Serene Master","serene_master.txt");
        real("Shape Stealer","shape_stealer.txt");
        real("Worship","worship.txt");
        real("Elderscale Wurm","elderscale_wurm.txt");
        real("Vorinclex","vorinclex_monstrous_raider.txt");
        real("Godsend","godsend.txt");
        var attackers=List.of("Bear","Bushido Bear","Flanking Bear","Frost Giant","Shivan Dragon","River Boa",
            "Sylvan Basilisk","Elven Warhounds","Shielded Bear","Shape Stealer","Godsend Bear");
        var blockers=List.of("Bear","Ogre","Bushido Bear","Flanking Bear","River Boa","Serene Master",
            "Shielded Bear","Big","Shape Stealer","Sylvan Basilisk","Shivan Dragon","Godsend Bear");
        try(var out=new PrintWriter(args[1])){
            for(int k=0;k<MANA.length;k++)for(int a=0;a<attackers.size();a++)for(int bl=0;bl<blockers.size();bl++){
                var game=game();
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                var atk=make(p,attackers.get(a));
                var blk=make(q,blockers.get(bl));
                field(p,List.of(atk),k);
                field(q,List.of(blk),k);
                var combat=new Combat(p);
                game.getPhaseHandler().setCombat(combat);
                combat.addAttacker(atk,q);
                combat.addBlocker(atk,blk);
                combat.setBlocked(atk,true);
                out.printf("pair %d %d %d %d %d %d %d %d %d %d %d %d %d%n",k,a,bl,
                    ComputerUtilCombat.predictPowerBonusOfAttacker(atk,blk,combat,false),
                    ComputerUtilCombat.predictToughnessBonusOfAttacker(atk,blk,combat,false),
                    ComputerUtilCombat.predictPowerBonusOfBlocker(atk,blk,false),
                    ComputerUtilCombat.predictToughnessBonusOfBlocker(atk,blk,false),
                    b(ComputerUtilCombat.canDestroyAttacker(q,atk,blk,combat,false)),
                    b(ComputerUtilCombat.canDestroyBlocker(q,blk,atk,combat,false)),
                    b(ComputerUtilCombat.attackerWouldBeDestroyed(p,atk,combat)),
                    b(ComputerUtilCombat.blockerWouldBeDestroyed(q,blk,combat)),
                    ComputerUtilCombat.dealsDamageAsBlocker(atk,blk),
                    ComputerUtilCombat.shieldDamage(atk,blk));
            }
            var configs=List.of(List.<String>of(),List.of("Worship","Bear"),List.of("Worship"),
                List.of("Elderscale Wurm"),List.of("Vorinclex"),List.of("Bear"));
            var threats=List.of("Bear","Big","Frost Giant","Infect","Infect Bear");
            for(String mode:List.of("Default","Cautious","Experimental","Reckless")){
                profile=mode;
                for(int cfg=0;cfg<configs.size();cfg++)for(int life:new int[]{1,3,6,7,10,20})
                for(int t=0;t<threats.size();t++)for(int poison:new int[]{0,7}){
                    var game=game();
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    q.setLife(life,null);
                    q.setCounters(forge.game.card.CounterEnumType.POISON,poison,null,false);
                    var atk=make(p,threats.get(t));
                    field(p,List.of(atk),0);
                    var own=new ArrayList<Card>();
                    for(var n:configs.get(cfg))own.add(make(q,n));
                    field(q,own,0);
                    var combat=new Combat(p);
                    game.getPhaseHandler().setCombat(combat);
                    combat.addAttacker(atk,q);
                    MyRandom.setRandom(new Random(7));
                    boolean danger=ComputerUtilCombat.lifeInDanger(q,combat);
                    boolean serious=ComputerUtilCombat.lifeInSeriousDanger(q,combat);
                    out.printf("danger %s %d %d %d %d %d %d %d %d%n",mode,cfg,life,t,poison,b(danger),b(serious),
                        ComputerUtilCombat.lifeThatWouldRemain(q,combat),ComputerUtilCombat.resultingPoison(q,combat));
                }
            }
            // attacker, blockers, mana configuration, defending life, Worship
            Object[][] scenarios={
                {"Bushido Bear",List.of("Bear"),0,20,false},
                {"Bushido Bear",List.of("Ogre"),0,20,false},
                {"Flanking Bear",List.of("Bear"),0,20,false},
                {"Flanking Bear",List.of("Ogre"),0,20,false},
                {"Frost Giant",List.of("Ogre","Ogre"),0,20,false},
                {"Frost Giant",List.of("Big"),0,20,false},
                {"Shivan Dragon",List.of("Archer"),0,20,false},
                {"Shivan Dragon",List.of("Archer"),1,20,false},
                {"River Boa",List.of("Ogre"),0,20,false},
                {"River Boa",List.of("Ogre"),2,20,false},
                {"Sylvan Basilisk",List.of("Ogre"),0,20,false},
                {"Sylvan Basilisk",List.of("Big"),0,20,false},
                {"Elven Warhounds",List.of("Bear"),0,20,false},
                {"Bear",List.of("Serene Master"),0,20,false},
                {"Big",List.of("Serene Master"),0,20,false},
                {"Bear",List.of("Shielded Bear"),0,20,false},
                {"Ogre",List.of("Bushido Bear"),0,20,false},
                {"Ogre",List.of("River Boa"),2,20,false},
                {"Big",List.of("Bear"),0,3,true},
                {"Big",List.of("Bear"),0,3,false},
            };
            for(String mode:List.of("Default","Cautious","Experimental","Reckless")){
                profile=mode;
                for(int s=0;s<scenarios.length;s++){
                    var row=scenarios[s];
                    var game=game();
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    q.setLife((Integer)row[3],null);
                    int k=(Integer)row[2];
                    var atk=make(p,(String)row[0]);
                    field(p,List.of(atk),k);
                    var guards=new ArrayList<Card>();
                    for(var n:(List<?>)row[1])guards.add(make(q,(String)n));
                    var own=new ArrayList<Card>(guards);
                    if((Boolean)row[4])own.add(make(q,"Worship"));
                    field(q,own,k);
                    var combat=new Combat(p);
                    game.getPhaseHandler().setCombat(combat);
                    combat.addAttacker(atk,q);
                    MyRandom.setRandom(new Random(7));
                    q.getController().declareBlockers(q,combat);
                    var mask=new StringBuilder();
                    for(var g:guards)mask.append(combat.getBlockers(atk).contains(g)?'1':'0');
                    out.printf("block %s %d %s%n",mode,s,mask);
                }
            }
            // Several attackers against the unblocked tally rules: attackers,
            // guards, tapped defending permanents, defending life, poison.
            Object[][] tallies={
                {List.of("Infect"),List.of("Sprout"),List.of("Vorinclex"),20,9},
                {List.of("Infect"),List.of("Sprout"),List.of(),20,9},
                {List.of("Infect Bear"),List.of("Sprout"),List.of("Vorinclex"),20,8},
                {List.of("Infect","Infect"),List.of("Sprout","Sprout"),List.of("Vorinclex"),20,8},
                {List.of("Infect","Infect"),List.of("Sprout","Sprout"),List.of(),20,8},
                {List.of("Big","Big"),List.of("Sprout"),List.of("Elderscale Wurm"),8,0},
                {List.of("Big","Big"),List.of("Sprout"),List.of("Elderscale Wurm"),10,0},
                {List.of("Big","Big"),List.of("Sprout"),List.of(),8,0},
            };
            for(String mode:List.of("Default","Cautious","Experimental","Reckless")){
                profile=mode;
                for(int s=0;s<tallies.length;s++){
                    var row=tallies[s];
                    var game=game();
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    q.setLife((Integer)row[3],null);
                    q.setCounters(forge.game.card.CounterEnumType.POISON,(Integer)row[4],null,false);
                    var atks=new ArrayList<Card>();
                    for(var n:(List<?>)row[0])atks.add(make(p,(String)n));
                    field(p,atks,0);
                    var guards=new ArrayList<Card>();
                    for(var n:(List<?>)row[1])guards.add(make(q,(String)n));
                    var own=new ArrayList<Card>(guards);
                    for(var n:(List<?>)row[2]){var c=make(q,(String)n);c.setTapped(true);own.add(c);}
                    field(q,own,0);
                    var combat=new Combat(p);
                    game.getPhaseHandler().setCombat(combat);
                    for(var atk:atks)combat.addAttacker(atk,q);
                    MyRandom.setRandom(new Random(7));
                    q.getController().declareBlockers(q,combat);
                    var mask=new StringBuilder();
                    for(var g:guards){
                        int which=0;
                        for(int i=0;i<atks.size();i++)if(combat.getBlockers(atks.get(i)).contains(g))which=i+1;
                        mask.append(which);
                    }
                    out.printf("tally %s %d %s%n",mode,s,mask);
                }
            }
        }
    }
}
