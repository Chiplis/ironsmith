// SPDX-License-Identifier: GPL-3.0-or-later
// Probe LifeGainAi, LifeLoseAi, LifeSetAi, PoisonAi, GameLossAi and AddTurnAi
// through Forge's own handlers on synthetic boards.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.ability.AbilityKey;
import forge.game.card.Card;
import forge.game.card.CounterEnumType;
import forge.game.combat.Combat;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.spellability.SpellAbility;
import forge.game.trigger.TriggerType;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class LifeReference extends ControlReference {
    // Healing Salve's life mode is probed on its own. CharmAi shuffles
    // the modes outside the seeded random source (see the Charm fixture).
    static final String[][] CARDS = {
        {"Name:Healing Salve","ManaCost:W","Types:Instant",
         "A:SP$ GainLife | ValidTgts$ Player | LifeAmount$ 3 | SpellDescription$ Target player gains 3 life.",
         "Oracle:Target player gains 3 life."},
        {"Name:Zuran Orb","ManaCost:0","Types:Artifact",
         "A:AB$ GainLife | Cost$ Sac<1/Land> | LifeAmount$ 2 | AILogic$ CriticalOnly | SpellDescription$ You gain 2 life.",
         "SVar:NonStackingEffect:True",
         "Oracle:Sacrifice a land: You gain 2 life."},
        {"Name:Sovereign's Bite","ManaCost:1 B","Types:Sorcery",
         "A:SP$ LoseLife | ValidTgts$ Player | TgtPrompt$ Select a player | LifeAmount$ 3 | SubAbility$ DBGainLife | SpellDescription$ Target player loses 3 life and you gain 3 life.",
         "SVar:DBGainLife:DB$ GainLife | LifeAmount$ 3",
         "Oracle:Target player loses 3 life and you gain 3 life."},
        {"Name:Exsanguinate","ManaCost:X B B","Types:Sorcery",
         "A:SP$ LoseLife | Defined$ Player.Opponent | LifeAmount$ X | SubAbility$ DBGainLife | SpellDescription$ Each opponent loses X life. You gain life equal to the life lost this way.",
         "SVar:DBGainLife:DB$ GainLife | Defined$ You | LifeAmount$ AFLifeLost | StackDescription$ You gain life equal to the life lost this way.",
         "SVar:X:Count$xPaid",
         "SVar:AFLifeLost:Number$0",
         "Oracle:Each opponent loses X life. You gain life equal to the life lost this way."},
        {"Name:Sorin Markov","ManaCost:3 B B B","Types:Legendary Planeswalker Sorin","Loyalty:4",
         "A:AB$ DealDamage | Cost$ AddCounter<2/LOYALTY> | Planeswalker$ True | ValidTgts$ Any | NumDmg$ 2 | SubAbility$ DBGainLife | SpellDescription$ CARDNAME deals 2 damage to any target and you gain 2 life.",
         "SVar:DBGainLife:DB$ GainLife | LifeAmount$ 2",
         "A:AB$ SetLife | Cost$ SubCounter<3/LOYALTY> | Planeswalker$ True | ValidTgts$ Opponent | LifeAmount$ 10 | SpellDescription$ Target opponent's life total becomes 10.",
         "A:AB$ ControlPlayer | Cost$ SubCounter<7/LOYALTY> | Planeswalker$ True | Ultimate$ True | ValidTgts$ Player | SpellDescription$ You control target player during that player's next turn.",
         "Oracle:[+2]: Sorin Markov deals 2 damage to any target and you gain 2 life.\\n[-3]: Target opponent's life total becomes 10.\\n[-7]: You control target player during that player's next turn."},
        {"Name:Blessed Wind","ManaCost:7 W W","Types:Sorcery",
         "A:SP$ SetLife | ValidTgts$ Player | LifeAmount$ 20 | SpellDescription$ Target player's life total becomes 20.",
         "Oracle:Target player's life total becomes 20."},
        {"Name:Time Walk","ManaCost:1 U","Types:Sorcery",
         "A:SP$ AddTurn | NumTurns$ 1 | SpellDescription$ Take an extra turn after this one.",
         "Oracle:Take an extra turn after this one."},
        {"Name:Sage of Hours","ManaCost:1 U","Types:Creature Human Wizard","PT:1/1",
         "T:Mode$ SpellCast | ValidActivatingPlayer$ You | TargetsValid$ Card.Self | TriggerZones$ Battlefield | Execute$ TrigPutCounter | TriggerDescription$ Heroic — Whenever you cast a spell that targets CARDNAME, put a +1/+1 counter on it.",
         "SVar:TrigPutCounter:DB$ PutCounter | Defined$ Self | CounterType$ P1P1 | CounterNum$ 1",
         "A:AB$ AddTurn | Cost$ SubCounter<All/P1P1> | Defined$ You | NumTurns$ X | SpellDescription$ For each five counters removed this way, take an extra turn after this one.",
         "SVar:X:SVar$CostCountersRemoved/DivideEvenlyDown.5",
         "Oracle:Heroic — Whenever you cast a spell that targets Sage of Hours, put a +1/+1 counter on it.\\nRemove all +1/+1 counters from Sage of Hours: For each five counters removed this way, take an extra turn after this one."},
    };
    static final String[] DROPLET = {"Name:Sun Droplet","ManaCost:2","Types:Artifact",
        "T:Mode$ DamageDoneOnce | ValidTarget$ You | Execute$ TrigPutCounter | TriggerZones$ Battlefield | TriggerDescription$ Whenever you're dealt damage, put that many charge counters on CARDNAME.",
        "T:Mode$ Phase | Phase$ Upkeep | ValidPlayer$ Player | IsPresent$ Card.Self+counters_GE1_CHARGE | Execute$ TrigGainLife | TriggerZones$ Battlefield | OptionalDecider$ You | TriggerDescription$ At the beginning of each upkeep, you may remove a charge counter from CARDNAME. If you do, you gain 1 life.",
        "SVar:TrigPutCounter:DB$ PutCounter | CounterType$ CHARGE | CounterNum$ X | Defined$ Self",
        "SVar:TrigGainLife:AB$ GainLife | Cost$ SubCounter<1/CHARGE> | LifeAmount$ 1 | Defined$ You",
        "SVar:X:TriggerCount$DamageAmount",
        "Oracle:Whenever you're dealt damage, put that many charge counters on Sun Droplet.\\nAt the beginning of each upkeep, you may remove a charge counter from Sun Droplet. If you do, you gain 1 life."};
    static final String[] PHAGE = {"Name:Phage the Untouchable","ManaCost:3 B B B B","Types:Legendary Creature Avatar Minion","PT:4/4",
        "T:Mode$ DamageDone | ValidSource$ Card.Self | ValidTarget$ Player | CombatDamage$ True | Execute$ TrigTheyLose | TriggerDescription$ Whenever NICKNAME deals combat damage to a player, that player loses the game.",
        "SVar:TrigTheyLose:DB$ LosesGame | Defined$ TriggeredTarget",
        "Oracle:Whenever Phage deals combat damage to a player, that player loses the game."};
    static final String[] SLIVER = {"Name:Virulent Sliver","ManaCost:G","Types:Creature Sliver","PT:1/1",
        "S:Mode$ Continuous | Affected$ Creature.Sliver | AddKeyword$ Poisonous:1 | Description$ All Sliver creatures have poisonous 1.",
        "Oracle:All Sliver creatures have poisonous 1."};
    static final String[] ANGEL = {"Name:Platinum Angel","ManaCost:7","Types:Artifact Creature Angel","PT:4/4",
        "K:Flying",
        "R:Event$ GameLoss | ActiveZones$ Battlefield | ValidPlayer$ You | Layer$ CantHappen | Description$ You can't lose the game and your opponents can't win the game.",
        "R:Event$ GameWin | ActiveZones$ Battlefield | ValidPlayer$ Opponent | Layer$ CantHappen | Secondary$ True | Description$ You can't lose the game and your opponents can't win the game.",
        "Oracle:Flying\\nYou can't lose the game and your opponents can't win the game."};

    // Cards that may be used at instant speed are probed in all four windows.
    static boolean instant(int card){return card==0||card==1||card==7;}

    static Card make(Player owner,String... script){
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of(script)),"TST",CardRarity.Common),owner);
    }

    static Game game(String name){
        var entries=List.of(registered("A"),registered("B"));
        var rules=new GameRules(GameType.Constructed);
        return new Game(entries,rules,new Match(rules,entries,name));
    }

    // Window 0: our main 1. 1: declare blockers, a 3/3 attacking us.
    // 2: our main 2. 3: the opponent's end step.
    static String cast(int card,int window,int life,int otherLife,int angel,int seed){
        var game=game("Life");
        var p=game.getPlayers().get(0);
        var q=game.getPlayers().get(1);
        var ph=game.getPhaseHandler();
        var turn=window==1||window==3?q:p;
        ph.devModeSet(new PhaseType[]{PhaseType.MAIN1,PhaseType.COMBAT_DECLARE_BLOCKERS,PhaseType.MAIN2,PhaseType.END_OF_TURN}[window],turn,false,5);
        p.setLife(life,null);
        q.setLife(otherLife,null);
        p.getZone(ZoneType.Hand).setCards(SpellReference.cards(p,2));
        q.getZone(ZoneType.Hand).setCards(SpellReference.cards(q,2));
        p.getZone(ZoneType.Library).setCards(SpellReference.cards(p,20));
        q.getZone(ZoneType.Library).setCards(SpellReference.cards(q,20));
        var field=new ArrayList<Card>();
        for(int i=0;i<3;i++)field.add(LandReference.land(p,0));
        for(int i=0;i<3;i++)field.add(LandReference.land(p,2));
        var unit=TrickReference.creature(p,2,"");
        unit.setSickness(false);
        field.add(unit);
        var host=make(p,CARDS[card]);
        boolean permanent=card==1||card==4||card==7;
        if(permanent)field.add(host);
        else{
            var hand=new ArrayList<>(p.getZone(ZoneType.Hand).getCards());
            hand.add(host);
            p.getZone(ZoneType.Hand).setCards(hand);
        }
        p.getZone(ZoneType.Battlefield).setCards(field);
        var enemy=TrickReference.creature(q,3,"");
        enemy.setSickness(false);
        var theirs=new ArrayList<Card>(List.of(enemy));
        if(angel==1)theirs.add(make(q,ANGEL));
        q.getZone(ZoneType.Battlefield).setCards(theirs);
        if(card==4){
            host.setCounters(CounterEnumType.LOYALTY,4);
        }
        if(card==7){
            host.setSickness(false);
            host.setCounters(CounterEnumType.P1P1,5);
        }
        game.getAction().checkStaticAbilities();
        if(window==1){
            var combat=new Combat(q);
            ph.setCombat(combat);
            combat.addAttacker(enemy,p);
        }
        SpellAbility sa;
        if(card==4)sa=host.getSpellAbilities().stream().filter(a->a.getApi()==forge.game.ability.ApiType.SetLife).findFirst().get();
        else if(permanent)sa=host.getSpellAbilities().stream().filter(SpellAbility::isActivatedAbility).findFirst().get();
        else sa=host.getFirstSpellAbility();
        sa.setActivatingPlayer(p);
        MyRandom.setRandom(new Random(seed));
        var result=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
        var who=sa.getTargets().getFirstTargetedPlayer();
        String target=!result.willingToPlay()?"-":who==p?"self":who==q?"foe":"-";
        Integer x=sa.getXManaCostPaid();
        return (result.willingToPlay()?"cast":result.decision().name())+" "+target+" "+(card==3&&result.willingToPlay()&&x!=null?x:-1);
    }

    // doTrigger for the optional upkeep payment of Sun Droplet, the combat
    // damage loss of Phage and the poisonous trigger of Virulent Sliver.
    static String trigger(int card,int combat,int life,int poison,int otherPoison,int angel,boolean mandatory){
        var game=game("Trigger");
        var p=game.getPlayers().get(0);
        var q=game.getPlayers().get(1);
        var ph=game.getPhaseHandler();
        ph.devModeSet(card==0?PhaseType.UPKEEP:PhaseType.COMBAT_DAMAGE,p,false,5);
        p.setLife(life,null);
        p.setCounters(CounterEnumType.POISON,poison,null,false);
        q.setCounters(CounterEnumType.POISON,otherPoison,null,false);
        var host=make(p,card==0?DROPLET:card==1?PHAGE:SLIVER);
        host.setSickness(false);
        if(card==0)host.setCounters(CounterEnumType.CHARGE,1+combat);
        p.getZone(ZoneType.Battlefield).setCards(List.of(host));
        q.getZone(ZoneType.Battlefield).setCards(angel==1?List.of(make(q,ANGEL)):List.of());
        game.getAction().checkStaticAbilities();
        if(card!=0&&combat==1){
            var c=new Combat(p);
            ph.setCombat(c);
            c.addAttacker(host,q);
        }
        var mode=card==0?TriggerType.Phase:TriggerType.DamageDone;
        var t=host.getTriggers().stream().filter(x->x.getMode()==mode).findFirst().get();
        var sa=t.ensureAbility();
        sa.setActivatingPlayer(p);
        if(card!=0){
            sa.setTriggeringObject(AbilityKey.Target,q);
            sa.setTriggeringObject(AbilityKey.Source,host);
        }
        MyRandom.setRandom(new Random(0));
        return SpellApiToAi.Converter.get(sa).doTrigger(p,sa,mandatory)?"yes":"no";
    }

    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        for(String type:LandReference.names) CardType.Constant.BASIC_TYPES.add(type);
        CardType.Constant.CREATURE_TYPES.addAll(List.of("Sliver","Angel","Avatar","Minion","Human","Wizard"));
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        int[] lives={1,4,10,20};
        try(var out=new PrintWriter(args[1])){
            for(String mode:List.of("Default","Cautious","Experimental","Reckless")){
                profile=mode;
                for(int seed=0;seed<4;seed++)
                for(int card=0;card<CARDS.length;card++)
                for(int window=0;window<4;window++){
                    if(!instant(card)&&(window&1)==1)continue;
                    for(int life:lives)for(int other:lives)
                        out.printf("cast %s %d %d %d %d %d 0 %s%n",mode,seed,card,window,life,other,cast(card,window,life,other,0,seed));
                }
            }
            profile="Default";
            // An opposing Platinum Angel: the opponent can't lose the game.
            for(int card=0;card<CARDS.length;card++)
            for(int window=0;window<4;window++){
                if(!instant(card)&&(window&1)==1)continue;
                for(int life:lives)for(int other:lives)
                    out.printf("cast Default 0 %d %d %d %d 1 %s%n",card,window,life,other,cast(card,window,life,other,1,0));
            }
            for(int card=0;card<3;card++)for(int combat=0;combat<2;combat++)
            for(int life:lives)for(int poison:new int[]{0,5,9})for(int other:new int[]{0,5,9})
            for(int angel=0;angel<2;angel++)for(int mandatory=0;mandatory<2;mandatory++)
                out.printf("trigger %d %d %d %d %d %d %d %s%n",card,combat,life,poison,other,angel,mandatory,
                    trigger(card,combat,life,poison,other,angel,mandatory==1));
        }
    }
}
