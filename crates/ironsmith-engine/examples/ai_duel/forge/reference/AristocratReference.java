// SPDX-License-Identifier: GPL-3.0-or-later
// SpecialAiLogic.doAristocratLogic and doAristocratWithCountersLogic through
// PumpAi (Aristocrat, AristocratCounters) and CountersPutAi
// (AristocratCounters) for four sacrifice outlets. Each row records whether
// the AI activates the outlet's sacrifice ability. "Sac" rows record which
// creature ComputerUtil.chooseSacrificeType pays the outlet's cost with
// (the script's AIPreference SacCost groups).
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

public class AristocratReference extends ControlReference {
    static final String[] OUTLETS={"n/nantuko_husk","f/falkenrath_aristocrat","c/carrion_feeder","t/thallid_omnivore"};

    static Card human(Player owner){
        return token(owner,"Human",1,1);
    }

    static Card token(Player owner,String type,int power,int toughness){
        var token=Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of("Name:"+type+" Token","ManaCost:no cost",
            "Types:Creature "+type,"PT:"+power+"/"+toughness,"Oracle:")),"TST",CardRarity.Common),owner);
        token.setGamePieceType(GamePieceType.TOKEN);
        return token;
    }

    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        CardType.Constant.BASIC_TYPES.add("Forest");
        CardType.Constant.CREATURE_TYPES.addAll(List.of("Human","Zombie","Insect","Vampire","Noble","Fungus","Saproling"));
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        var scripts=new ArrayList<CardRules>();
        for(String name:OUTLETS)scripts.add(CardRules.fromScript(Files.readAllLines(Path.of(args[0],"cardsfolder",name+".txt"))));
        try(var out=new PrintWriter(args[1])){
            for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                for(int outlet=0;outlet<OUTLETS.length;outlet++)
                // Windows: own main 1, own declare blockers, opponent's
                // declare blockers, opponent's main 1.
                for(int window=0;window<4;window++)
                // Combat: own declare blockers 0 unblocked, 1 blocked by a
                // 2/2, 2 by a 4/4; opponent's declare blockers 0 a 2/2
                // attacks unblocked, 1 the outlet blocks it, 2 blocks a 4/4.
                for(int cfg=0;cfg<(window==1||window==2?3:1);cfg++)
                // Victim: 0 none, 1 a 2/2 ally that loses its combat
                // against a 3/3. Stack: 0 none, 1 three damage to the
                // victim, 2 three damage to the outlet.
                for(int vs=0;vs<5;vs++)
                for(int life:window==1&&cfg==0?new int[]{3,6}:new int[]{6})
                for(int lands:window==1&&cfg==0?new int[]{0,2}:new int[]{0})
                for(int fodder=0;fodder<4;fodder++)
                for(int seed=0;seed<4;seed++){
                    if(outlet==2&&window==2&&cfg>0)continue; // Carrion Feeder can't block
                    int victim=vs<2?0:1;
                    int stack=new int[]{0,2,0,1,2}[vs];
                    var entries=List.of(registered("A"),registered("B"));
                    var rules=new GameRules(GameType.Constructed);
                    var game=new Game(entries,rules,new Match(rules,entries,"Aristocrat"));
                    game.setAge(GameStage.Play);
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    var ph=game.getPhaseHandler();
                    boolean own=window<2;
                    ph.devModeSet(window==0||window==3?PhaseType.MAIN1:PhaseType.COMBAT_DECLARE_BLOCKERS,own?p:q,false,7);
                    q.setLife(life,null);
                    var source=Card.fromPaperCard(new PaperCard(scripts.get(outlet),"TST",CardRarity.Common),p);
                    source.setSickness(false);
                    var mine=new ArrayList<Card>();
                    mine.add(source);
                    for(int i=0;i<2;i++)mine.add(LandReference.land(p,4));
                    for(int i=0;i<fodder;i++){
                        var t=human(p);
                        t.setSickness(false);
                        mine.add(t);
                    }
                    Card ally=null;
                    if(victim==1){
                        ally=TrickReference.creature(p,2,"");
                        ally.setSickness(false);
                        mine.add(ally);
                    }
                    p.getZone(ZoneType.Battlefield).setCards(mine);
                    var theirs=new ArrayList<Card>();
                    for(int i=0;i<lands;i++)theirs.add(LandReference.land(q,4));
                    Card foe=null;
                    if(window==1&&cfg>0||window==2){
                        foe=TrickReference.creature(q,window==1?cfg*2:cfg==2?4:2,"");
                        foe.setSickness(false);
                        theirs.add(foe);
                    }
                    Card brute=null;
                    if(victim==1&&(window==1||window==2)){
                        brute=TrickReference.creature(q,3,"");
                        brute.setSickness(false);
                        theirs.add(brute);
                    }
                    q.getZone(ZoneType.Battlefield).setCards(theirs);
                    if(window==1){
                        var combat=new Combat(p);
                        ph.setCombat(combat);
                        combat.addAttacker(source,q);
                        if(foe!=null){
                            combat.addBlocker(source,foe);
                            combat.setBlocked(source,true);
                        }
                        if(brute!=null){
                            combat.addAttacker(ally,q);
                            combat.addBlocker(ally,brute);
                            combat.setBlocked(ally,true);
                        }
                    }else if(window==2){
                        var combat=new Combat(q);
                        ph.setCombat(combat);
                        combat.addAttacker(foe,p);
                        if(cfg>0){
                            combat.addBlocker(foe,source);
                            combat.setBlocked(foe,true);
                        }
                        if(brute!=null){
                            combat.addAttacker(brute,p);
                            combat.addBlocker(brute,ally);
                            combat.setBlocked(brute,true);
                        }
                    }
                    if(stack>0){
                        var spell=fixture(q,false,0,0,"");
                        spell.setType(CardType.parse("Instant",false));
                        var burn=forge.game.ability.AbilityFactory.getAbility("SP$ DealDamage | ValidTgts$ Creature | NumDmg$ 3 | Cost$ R | SpellDescription$ Test",spell);
                        burn.setActivatingPlayer(q);
                        burn.getTargets().add(stack==1?ally:source);
                        game.getStack().add(burn);
                    }
                    var sa=source.getSpellAbilities().stream().filter(a->a.hasParam("AILogic")).findFirst().get();
                    sa.setActivatingPlayer(p);
                    MyRandom.setRandom(new Random(seed));
                    var decision=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                    out.printf("%s %d %d %d %d %d %d %d %d %d%n",mode,outlet,window,cfg,vs,life,lands,fodder,seed,decision.willingToPlay()?1:0);
                }
            }
            // Sacrifice choice: humans 1/1 Human tokens, then wall a 0/1
            // creature, big a 2/2 creature, and last sap a 1/1 Saproling
            // token. The row records the index of the sacrificed creature
            // among them.
            profile="Default";
            for(int outlet=0;outlet<OUTLETS.length;outlet++)
            for(int humans=0;humans<3;humans++)
            for(int wall=0;wall<2;wall++)
            for(int big=0;big<2;big++)
            for(int sap=0;sap<2;sap++){
                if(humans+wall+big+sap==0)continue;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Aristocrat"));
                game.setAge(GameStage.Play);
                var p=game.getPlayers().get(0);
                game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,7);
                var source=Card.fromPaperCard(new PaperCard(scripts.get(outlet),"TST",CardRarity.Common),p);
                source.setSickness(false);
                var mine=new ArrayList<Card>();
                mine.add(source);
                for(int i=0;i<2;i++)mine.add(LandReference.land(p,4));
                var others=new ArrayList<Card>();
                for(int i=0;i<humans;i++)others.add(human(p));
                if(wall==1)others.add(Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of("Name:Wall Probe","ManaCost:3",
                    "Types:Creature","PT:0/1","Oracle:Probe.")),"TST",CardRarity.Common),p));
                if(big==1)others.add(TrickReference.creature(p,2,""));
                if(sap==1)others.add(token(p,"Saproling",1,1));
                for(var c:others)c.setSickness(false);
                mine.addAll(others);
                p.getZone(ZoneType.Battlefield).setCards(mine);
                var sa=source.getSpellAbilities().stream().filter(a->a.hasParam("AILogic")).findFirst().get();
                sa.setActivatingPlayer(p);
                MyRandom.setRandom(new Random(0));
                var cost=(forge.game.cost.CostSacrifice)sa.getPayCosts().getCostParts().stream()
                    .filter(c->c instanceof forge.game.cost.CostSacrifice).findFirst().get();
                var chosen=ComputerUtil.chooseSacrificeType(p,cost.getType(),sa,null,false,1,null);
                int index=chosen==null||chosen.isEmpty()?-1:others.indexOf(chosen.getFirst());
                out.printf("Sac %d %d %d %d %d %d%n",outlet,humans,wall,big,sap,index);
            }
        }
    }
}
