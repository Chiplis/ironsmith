// SPDX-License-Identifier: GPL-3.0-or-later
// Single-card AI logics: Goryo's Vengeance (ChangeZoneAi BeforeCombat),
// Capsize (PriorityOptionalCost with and without buyback), Surprise
// Deployment (SurpriseBlock), Urza, Lord High Artificer (ShuffleAi
// OwnMain2), the other shuffle-first cards Mind's Desire (Always),
// Hazoret's Undying Fury and Magus of the Mind (no logic) and Aetherborn
// Marauder (CountersMoveAi FromValid). Real card scripts come from the
// pinned checkout.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.ability.ApiType;
import forge.game.card.Card;
import forge.game.card.CardCollection;
import forge.game.card.CounterEnumType;
import forge.game.combat.Combat;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.spellability.SpellAbility;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.nio.file.*;
import java.util.*;

public class OneCardReference extends ControlReference {
    static String res;
    static final Map<String,CardRules> scripts=new HashMap<>();

    static CardRules script(String file){
        return scripts.computeIfAbsent(file,f->{
            try{
                return CardRules.fromScript(Files.readAllLines(Path.of(res,"cardsfolder",f.substring(0,1),f+".txt")));
            }catch(Exception e){throw new RuntimeException(e);}
        });
    }

    // Keys: S Swamp, I Island, P Plains, R Mountain; L a legendary 5/5 creature card
    // (mana value 5), N a nonlegendary 4/4 (4), W a white 2/2 (2), a digit
    // n an n/n colorless creature with mana value n, A an artifact.
    static Card make(Player owner,char k){
        CardRules rules=scripts.computeIfAbsent("probe"+k,key->{
            var lines=new ArrayList<>(List.of("Name:Probe"+k,"Oracle:"));
            switch(k){
                case 'S'->lines.addAll(List.of("ManaCost:no cost","Types:Basic Land Swamp"));
                case 'I'->lines.addAll(List.of("ManaCost:no cost","Types:Basic Land Island"));
                case 'P'->lines.addAll(List.of("ManaCost:no cost","Types:Basic Land Plains"));
                case 'R'->lines.addAll(List.of("ManaCost:no cost","Types:Basic Land Mountain"));
                case 'L'->lines.addAll(List.of("ManaCost:5","Types:Legendary Creature Spirit","PT:5/5"));
                case 'N'->lines.addAll(List.of("ManaCost:4","Types:Creature Spirit","PT:4/4"));
                case 'W'->lines.addAll(List.of("ManaCost:1 W","Types:Creature Soldier","PT:2/2"));
                case 'A'->lines.addAll(List.of("ManaCost:2","Types:Artifact"));
                default->{
                    int n=k-'0';
                    if(n<1||n>9)throw new AssertionError(k);
                    lines.addAll(List.of("ManaCost:"+n,"Types:Creature","PT:"+n+"/"+n));
                }
            }
            return CardRules.fromScript(lines);
        });
        return Card.fromPaperCard(new PaperCard(rules,"TST",CardRarity.Common),owner);
    }

    static List<Card> cards(Player owner,String keys){
        var out=new ArrayList<Card>();
        for(char k:keys.toCharArray())if(k!='-')out.add(make(owner,k));
        return out;
    }

    static Card real(Player owner,String file){
        return Card.fromPaperCard(new PaperCard(script(file),"TST",CardRarity.Common),owner);
    }

    static String key(Card c){
        if(c==null)return "-";
        var name=c.getName();
        return name.startsWith("Probe")?(c.getOwner().getId()==0?"0":"1")+name.substring(5):"?";
    }

    static Game game(){
        var entries=List.of(registered("A"),registered("B"));
        var rules=new GameRules(GameType.Constructed);
        var game=new Game(entries,rules,new Match(rules,entries,"OneCard"));
        game.setAge(GameStage.Play);
        return game;
    }

    // Window: phase, and whether it is our turn.
    static PhaseType[] PHASES;
    static PhaseType[] phases(){
        return new PhaseType[]{PhaseType.MAIN1,PhaseType.COMBAT_BEGIN,PhaseType.COMBAT_DECLARE_ATTACKERS,
            PhaseType.COMBAT_DECLARE_BLOCKERS,PhaseType.MAIN2,PhaseType.END_OF_TURN};
    }

    static void attack(Game game,Player attacker,Player defender,List<Card> units){
        var combat=new Combat(attacker);
        game.getPhaseHandler().setCombat(combat);
        for(var c:units)combat.addAttacker(c,defender);
    }

    static String decide(SpellAbility sa,Player p,int seed){
        sa.resetTargets();
        MyRandom.setRandom(new Random(seed));
        var decision=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
        var target=decision.willingToPlay()?sa.getTargets().getFirstTargetedCard():null;
        return (decision.willingToPlay()?"1":"0")+key(target);
    }

    public static void main(String[] args)throws Exception{
        res=args[0];
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        for(String t:List.of("Forest","Swamp","Island","Mountain","Plains"))CardType.Constant.BASIC_TYPES.add(t);
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        PHASES=phases();
        var empty=Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        try(var out=new PrintWriter(args[1])){
            for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                // G: Goryo's Vengeance, AILogic$ BeforeCombat. Phase index
                // and turn: 0..5 are PHASES on our turn, 6 is the
                // opponent's end step, 7 the opponent's declare attackers.
                for(String grave:List.of("-","L","N","LN"))
                for(int window=0;window<8;window++){
                    var game=game();
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    boolean ours=window<6;
                    var phase=window<6?PHASES[window]:window==6?PhaseType.END_OF_TURN:PhaseType.COMBAT_DECLARE_ATTACKERS;
                    game.getPhaseHandler().devModeSet(phase,ours?p:q,false,7);
                    var host=real(p,"goryos_vengeance");
                    var field=cards(p,"SS");
                    for(var c:field)c.setSickness(false);
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    p.getZone(ZoneType.Hand).setCards(List.of(host));
                    p.getZone(ZoneType.Graveyard).setCards(cards(p,grave));
                    p.getZone(ZoneType.Library).setCards(cards(p,"SSSS"));
                    var enemy=cards(q,"3");
                    for(var c:enemy)c.setSickness(false);
                    q.getZone(ZoneType.Battlefield).setCards(enemy);
                    q.getZone(ZoneType.Library).setCards(cards(q,"SSSS"));
                    if(window==7)attack(game,q,p,enemy);
                    var sa=host.getFirstSpellAbility();
                    sa.setActivatingPlayer(p);
                    out.printf("G %s %s %d",mode,grave,window);
                    for(int seed=0;seed<4;seed++)out.print(" "+decide(sa,p,seed));
                    out.println();
                }
                // K: Capsize, AILogic$ PriorityOptionalCost. Windows: our
                // first main phase, the opponent's declare blockers step
                // with their 4/4 attacking, and the opponent's end step.
                // Records the decision for the spell without and with
                // buyback.
                for(int lands:new int[]{3,6})
                for(int copies=1;copies<=2;copies++)
                for(int life:new int[]{20,3})
                for(int window=0;window<3;window++){
                    var game=game();
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    var phase=new PhaseType[]{PhaseType.MAIN1,PhaseType.COMBAT_DECLARE_BLOCKERS,PhaseType.END_OF_TURN}[window];
                    game.getPhaseHandler().devModeSet(phase,window==0?p:q,false,7);
                    p.setLife(life,null);
                    var host=real(p,"capsize");
                    var hand=new ArrayList<Card>(List.of(host));
                    if(copies==2)hand.add(real(p,"capsize"));
                    p.getZone(ZoneType.Hand).setCards(hand);
                    var field=cards(p,"I".repeat(lands));
                    for(var c:field)c.setSickness(false);
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    p.getZone(ZoneType.Library).setCards(cards(p,"IIII"));
                    var enemy=cards(q,"4");
                    for(var c:enemy)c.setSickness(false);
                    q.getZone(ZoneType.Battlefield).setCards(enemy);
                    q.getZone(ZoneType.Library).setCards(cards(q,"IIII"));
                    if(window==1)attack(game,q,p,enemy);
                    var base=host.getFirstSpellAbility();
                    base.setActivatingPlayer(p);
                    var buyback=GameActionUtil.addOptionalCosts(base,GameActionUtil.getOptionalCostValues(base));
                    buyback.setActivatingPlayer(p);
                    if(!buyback.getOptionalCosts().iterator().hasNext())throw new AssertionError("buyback");
                    out.printf("K %s %d %d %d %d",mode,lands,copies,life,window);
                    for(int seed=0;seed<4;seed++)out.print(" "+decide(base,p,seed)+"/"+decide(buyback,p,seed));
                    out.println();
                }
                // B: Surprise Deployment, AILogic$ SurpriseBlock, in every
                // combat step of either turn, with a nonwhite, a white or
                // no creature in hand.
                for(String held:List.of("-","3","W","3W"))
                for(int window=0;window<6;window++){
                    var game=game();
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    boolean ours=window>=3;
                    var phase=PHASES[1+window%3];
                    game.getPhaseHandler().devModeSet(phase,ours?p:q,false,7);
                    var host=real(p,"surprise_deployment");
                    var hand=new ArrayList<Card>(List.of(host));
                    hand.addAll(cards(p,held));
                    p.getZone(ZoneType.Hand).setCards(hand);
                    var field=cards(p,"PPPP");
                    for(var c:field)c.setSickness(false);
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    p.getZone(ZoneType.Library).setCards(cards(p,"PPPP"));
                    var enemy=cards(q,"2");
                    for(var c:enemy)c.setSickness(false);
                    q.getZone(ZoneType.Battlefield).setCards(enemy);
                    q.getZone(ZoneType.Library).setCards(cards(q,"PPPP"));
                    if(!ours&&window%3>0)attack(game,q,p,enemy);
                    var sa=host.getFirstSpellAbility();
                    sa.setActivatingPlayer(p);
                    out.printf("B %s %s %d",mode,held,window);
                    for(int seed=0;seed<4;seed++)out.print(" "+decide(sa,p,seed));
                    out.println();
                }
                // U: Urza, Lord High Artificer's {5} shuffle, AILogic$
                // OwnMain2, in each window of either turn.
                for(int window=0;window<12;window++){
                    var game=game();
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    boolean ours=window<6;
                    game.getPhaseHandler().devModeSet(PHASES[window%6],ours?p:q,false,7);
                    var host=real(p,"urza_lord_high_artificer");
                    var field=cards(p,"IIIII");
                    field.add(host);
                    for(var c:field)c.setSickness(false);
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    p.getZone(ZoneType.Library).setCards(cards(p,"I3I5"));
                    q.getZone(ZoneType.Library).setCards(cards(q,"IIII"));
                    var sa=host.getSpellAbilities().stream().filter(a->a.getApi()==ApiType.Shuffle).findFirst().orElseThrow();
                    sa.setActivatingPlayer(p);
                    out.printf("U %s %d",mode,window);
                    for(int seed=0;seed<4;seed++)out.print(" "+decide(sa,p,seed));
                    out.println();
                }
                // D: other shuffle-first cards in the same windows. Mind's
                // Desire (AILogic$ Always), Hazoret's Undying Fury (no
                // AILogic) cast from hand, and Magus of the Mind's
                // sacrifice ability (no AILogic). Six lands of the card's
                // color.
                for(String file:List.of("minds_desire","hazorets_undying_fury","magus_of_the_mind"))
                for(int window=0;window<12;window++){
                    var game=game();
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    boolean ours=window<6;
                    game.getPhaseHandler().devModeSet(PHASES[window%6],ours?p:q,false,7);
                    var host=real(p,file);
                    var field=cards(p,file.startsWith("hazoret")?"RRRRRR":"IIIIII");
                    if(file.startsWith("magus"))field.add(host);
                    else p.getZone(ZoneType.Hand).setCards(List.of(host));
                    for(var c:field)c.setSickness(false);
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    p.getZone(ZoneType.Library).setCards(cards(p,"I3I5"));
                    q.getZone(ZoneType.Library).setCards(cards(q,"IIII"));
                    var sa=host.getSpellAbilities().stream().filter(a->a.getApi()==ApiType.Shuffle).findFirst().orElseThrow();
                    sa.setActivatingPlayer(p);
                    out.printf("D %s %s %d",mode,file,window);
                    for(int seed=0;seed<4;seed++)out.print(" "+decide(sa,p,seed));
                    out.println();
                }
            }
            // M: Aetherborn Marauder, AILogic$ FromValid. The donors are
            // chosen with chooseCardsForEffect, then each moves the maximum
            // (chooseNumber). Keys are permanents we control: a digit n is
            // an n/n creature with n +1/+1 counters, A an artifact with two.
            profile="Default";
            for(String mine:List.of("-","1","12","A","1A","A2","3A1")){
                var game=game();
                var p=game.getPlayers().get(0);
                game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,7);
                var host=real(p,"aetherborn_marauder");
                var donors=cards(p,mine);
                for(var c:donors)c.setCounters(CounterEnumType.P1P1,c.isCreature()?c.getBaseToughness():2);
                var field=new ArrayList<Card>(donors);
                field.add(host);
                p.getZone(ZoneType.Battlefield).setCards(field);
                var sa=host.getTriggers().get(0).ensureAbility();
                sa.setActivatingPlayer(p);
                var valid=new CardCollection(donors);
                MyRandom.setRandom(new Random(0));
                var chosen=p.getController().chooseCardsForEffect(valid,sa,"",0,valid.size(),true,new HashMap<>());
                var ai=SpellApiToAi.Converter.get(sa);
                out.printf("M %s",mine);
                for(var c:donors){
                    int n=c.getCounters(CounterEnumType.P1P1);
                    out.print(" "+(chosen.contains(c)?ai.chooseNumber(p,sa,0,n,new HashMap<>()):0));
                }
                out.println();
            }
        }
    }
}
