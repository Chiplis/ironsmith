// SPDX-License-Identifier: GPL-3.0-or-later
// DamagePreventAi, RegenerateAi and PhasesAi: prevention, regeneration and
// phase-out against burn, destruction and exile on the stack, combat
// where our blocker or attacker would die, and an existing regeneration
// shield. Mandatory targeted triggers and Change of Plans' phase choice.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.ability.AbilityFactory;
import forge.game.ability.ApiType;
import forge.game.card.Card;
import forge.game.card.CardCollection;
import forge.game.combat.Combat;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.spellability.SpellAbility;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class PreventReference extends ControlReference {
    static final String[][] CARDS={
        // Healing Salve's prevention mode. CharmAi shuffles the two modes
        // independently of the seeded random source.
        {"Name:Healing Salve","ManaCost:W","Types:Instant",
            "A:SP$ PreventDamage | ValidTgts$ Any | Amount$ 3 | SpellDescription$ Prevent the next 3 damage that would be dealt to any target this turn.",
            "Oracle:Salve."},
        {"Name:Samite Healer","ManaCost:1 W","Types:Creature Human Cleric","PT:1/1",
            "A:AB$ PreventDamage | Cost$ T | ValidTgts$ Any | Amount$ 1 | SpellDescription$ Prevent.",
            "SVar:NonCombatPriority:10","Oracle:Prevent."},
        {"Name:River Boa","ManaCost:1 G","Types:Creature Snake","PT:2/1","K:Landwalk:Island",
            "A:AB$ Regenerate | Cost$ G | SpellDescription$ Regenerate CARDNAME.","Oracle:Regenerate."},
        {"Name:Drudge Skeletons","ManaCost:1 B","Types:Creature Skeleton","PT:1/1",
            "A:AB$ Regenerate | Cost$ B | SpellDescription$ Regenerate CARDNAME.","Oracle:Regenerate."},
        {"Name:Wrap in Vigor","ManaCost:1 G","Types:Instant",
            "A:SP$ Regenerate | Defined$ Valid Creature.YouCtrl | SpellDescription$ Regenerate each creature you control.",
            "Oracle:Regenerate."},
        {"Name:Teferi's Protection","ManaCost:2 W","Types:Instant",
            "A:SP$ Effect | Duration$ UntilYourNextTurn | StaticAbilities$ STCantChange | SubAbility$ DBPump | SpellDescription$ Protect.",
            "SVar:DBPump:DB$ Pump | Defined$ You | Duration$ UntilYourNextTurn | KW$ Protection from everything | SubAbility$ DBPhases",
            "SVar:STCantChange:Mode$ CantChangeLife | ValidPlayer$ You | Description$ Your life total can't change.",
            "SVar:DBPhases:DB$ Phases | Defined$ Valid Permanent.YouCtrl | SubAbility$ DBChange",
            "SVar:DBChange:DB$ ChangeZone | Origin$ Stack | Destination$ Exile","Oracle:Protect."},
        {"Name:Death Ward","ManaCost:W","Types:Instant",
            "A:SP$ Regenerate | ValidTgts$ Creature | SpellDescription$ Regenerate target creature.","Oracle:Regenerate."},
        {"Name:Shield of the Ages","ManaCost:2","Types:Artifact",
            "A:AB$ PreventDamage | Cost$ 2 | Defined$ You | Amount$ 1 | SpellDescription$ Prevent.","Oracle:Prevent."},
        {"Name:Rainbow Efreet","ManaCost:3 U","Types:Creature Efreet","PT:3/1","K:Flying",
            "A:AB$ Phases | Cost$ U U | Defined$ Self | SpellDescription$ CARDNAME phases out.","Oracle:Phase."},
        {"Name:Reality Ripple","ManaCost:1 U","Types:Instant",
            "A:SP$ Phases | ValidTgts$ Artifact,Creature,Land | TgtPrompt$ Select target artifact, creature or land | IsCurse$ True | SpellDescription$ Phase.",
            "Oracle:Phase."},
    };
    // Threats cast by the opponent: none, 3 damage to the victim, destroy
    // the victim, 3 damage to us, 1 damage to the victim, exile the victim.
    static final String[][] THREATS={
        null,
        {"Name:Threat","ManaCost:R","Types:Instant","A:SP$ DealDamage | ValidTgts$ Creature | NumDmg$ 3 | SpellDescription$ Hit.","Oracle:Hit."},
        {"Name:Threat","ManaCost:B","Types:Instant","A:SP$ Destroy | ValidTgts$ Creature | SpellDescription$ Hit.","Oracle:Hit."},
        {"Name:Threat","ManaCost:R","Types:Instant","A:SP$ DealDamage | ValidTgts$ Player | NumDmg$ 3 | SpellDescription$ Hit.","Oracle:Hit."},
        {"Name:Threat","ManaCost:R","Types:Instant","A:SP$ DealDamage | ValidTgts$ Creature | NumDmg$ 1 | SpellDescription$ Hit.","Oracle:Hit."},
        {"Name:Threat","ManaCost:W","Types:Instant","A:SP$ ChangeZone | ValidTgts$ Creature | Origin$ Battlefield | Destination$ Exile | SpellDescription$ Hit.","Oracle:Hit."},
    };

    static Card make(Player owner,String... lines){
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of(lines)),"TST",CardRarity.Common),owner);
    }
    static Card body(Player owner,String name,int cmc,int n){
        return make(owner,"Name:"+name,"ManaCost:"+cmc,"Types:Creature Soldier","PT:"+n+"/"+n,"Oracle:"+name+".");
    }

    // Opposing creatures: none, a 4/4, a 4/4, a 1/1, two 4/4s.
    static List<Card> enemies(Player q,int e){
        var list=new ArrayList<Card>();
        switch(e){
            case 1,2->list.add(body(q,"Enemy",4,4));
            case 3->list.add(body(q,"Enemy",1,1));
            case 4->{
                list.add(body(q,"Enemy",4,4));
                list.add(body(q,"Enemy",4,4));
            }
            default->{}
        }
        return list;
    }

    // Combat in a declare blockers window. On the opponent's turn the
    // first enemy attacks us, blocked by the victim unless e is 2; the
    // second enemy is blocked by Pal. On our turn the victim (and Pal for
    // e 4) attacks, blocked by the enemies unless e is 2.
    static void fight(Combat combat,boolean own,int e,Card victim,Card pal,List<Card> foes,Player p,Player q){
        if(e==0)return;
        if(own){
            combat.addAttacker(victim,q);
            if(e==4)combat.addAttacker(pal,q);
            if(e!=2){
                combat.addBlocker(victim,foes.get(0));
                combat.setBlocked(victim,true);
            }
            if(e==4){
                combat.addBlocker(pal,foes.get(1));
                combat.setBlocked(pal,true);
            }
        }else{
            for(var f:foes)combat.addAttacker(f,p);
            if(e!=2){
                combat.addBlocker(foes.get(0),victim);
                combat.setBlocked(foes.get(0),true);
            }
            if(e==4){
                combat.addBlocker(foes.get(1),pal);
                combat.setBlocked(foes.get(1),true);
            }
        }
    }

    static int encode(Object o,List<Card> all,Player p,Player q){
        if(o==null)return -1;
        if(o==p)return 100;
        if(o==q)return 101;
        return all.indexOf(o);
    }

    static Object firstTarget(SpellAbility sa){
        for(var s=sa;s!=null;s=s.getSubAbility()){
            if(s.usesTargeting()&&!s.getTargets().isEmpty())return s.getTargets().get(0);
        }
        return null;
    }

    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        CardType.Constant.BASIC_TYPES.add("Forest");
        CardType.Constant.BASIC_TYPES.add("Island");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        PhaseType[] WINDOWS={PhaseType.MAIN1,PhaseType.COMBAT_DECLARE_BLOCKERS,
            PhaseType.COMBAT_DECLARE_BLOCKERS,PhaseType.MAIN2};
        try(var out=new PrintWriter(args[1])){
            for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                for(int k=0;k<CARDS.length;k++)
                for(int w=0;w<WINDOWS.length;w++)
                for(int t=0;t<THREATS.length;t++)
                for(int e=0;e<=4;e++)
                for(int life:new int[]{3,20})
                for(int shield=0;shield<2;shield++)
                for(int seed=0;seed<4;seed++){
                    var entries=List.of(registered("A"),registered("B"));
                    var rules=new GameRules(GameType.Constructed);
                    var game=new Game(entries,rules,new Match(rules,entries,"Prevent"));
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    boolean own=w>=2;
                    var ph=game.getPhaseHandler();
                    ph.devModeSet(WINDOWS[w],own?p:q,false,7);
                    p.setLife(life,null);
                    var unit=body(p,"Unit",3,3);
                    var pal=body(p,"Pal",1,1);
                    var mine=new ArrayList<Card>(List.of(unit,pal));
                    var card=make(p,CARDS[k]);
                    boolean permanent=card.isPermanent();
                    if(permanent){
                        mine.add(card);
                    }else{
                        p.getZone(ZoneType.Hand).setCards(List.of(card));
                    }
                    p.getZone(ZoneType.Battlefield).setCards(mine);
                    var victim=permanent&&card.isCreature()?card:unit;
                    var foes=enemies(q,e);
                    q.getZone(ZoneType.Battlefield).setCards(foes);
                    for(var c:mine)c.setSickness(false);
                    for(var c:foes)c.setSickness(false);
                    var all=new ArrayList<Card>(mine);
                    all.addAll(foes);
                    if(shield==1)victim.incShieldCount();
                    if(w==1||w==2){
                        var combat=new Combat(own?p:q);
                        ph.setCombat(combat);
                        fight(combat,own,e,victim,pal,foes,p,q);
                    }
                    if(THREATS[t]!=null){
                        var host=make(q,THREATS[t]);
                        var threat=host.getFirstSpellAbility();
                        threat.setActivatingPlayer(q);
                        if(t==3)threat.getTargets().add(p);
                        else threat.getTargets().add(victim);
                        game.getStack().add(threat);
                    }
                    SpellAbility sa=null;
                    for(var a:card.getSpellAbilities()){
                        if(a.getApi()!=ApiType.PermanentCreature&&a.getApi()!=ApiType.PermanentNoncreature)sa=a;
                    }
                    sa.setActivatingPlayer(p);
                    MyRandom.setRandom(new Random(seed));
                    var decision=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                    boolean will=decision.willingToPlay();
                    int target=will?encode(firstTarget(sa),all,p,q):-1;
                    int next=MyRandom.getRandom().nextInt(100);
                    out.printf("%s %d %d %d %d %d %d %d %d %d %d%n",mode,k,w,t,e,life,shield,seed,
                        will?1:0,target,next);
                }
                if(!mode.equals("Default"))continue;
                // Mandatory targeted triggers: PhasesAi.phasesUnpreferredTargeting,
                // RegenerateAi.regenMandatoryTarget and
                // DamagePreventAi.preventDamageMandatoryTarget.
                String[] triggers={
                    "DB$ Phases | ValidTgts$ Creature | SpellDescription$ Target creature phases out.",
                    "DB$ Regenerate | ValidTgts$ Creature | SpellDescription$ Regenerate target creature.",
                    "DB$ PreventDamage | ValidTgts$ Any | Amount$ 3 | SpellDescription$ Prevent.",
                };
                for(int kind=0;kind<triggers.length;kind++)
                for(int w=0;w<WINDOWS.length;w++)
                for(int ours=0;ours<3;ours++)
                for(int e=0;e<=4;e++)
                for(int shield=0;shield<2;shield++){
                    var entries=List.of(registered("A"),registered("B"));
                    var rules=new GameRules(GameType.Constructed);
                    var game=new Game(entries,rules,new Match(rules,entries,"Prevent"));
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    boolean own=w>=2;
                    var ph=game.getPhaseHandler();
                    ph.devModeSet(WINDOWS[w],own?p:q,false,7);
                    var host=kind==0
                        ?make(p,"Name:Shimmering Efreet","ManaCost:2 U","Types:Creature Efreet","PT:2/2","K:Flying","Oracle:Efreet.")
                        :make(p,"Name:Host","ManaCost:2","Types:Artifact","Oracle:Host.");
                    var unit=body(p,"Unit",3,3);
                    var pal=body(p,"Pal",1,1);
                    var mine=new ArrayList<Card>();
                    if(ours>=1)mine.add(unit);
                    if(ours>=2)mine.add(pal);
                    var all=new ArrayList<Card>(mine);
                    mine.add(host);
                    p.getZone(ZoneType.Battlefield).setCards(mine);
                    var foes=enemies(q,e);
                    q.getZone(ZoneType.Battlefield).setCards(foes);
                    for(var c:mine)c.setSickness(false);
                    for(var c:foes)c.setSickness(false);
                    all.addAll(foes);
                    all.add(host);
                    if(shield==1)unit.incShieldCount();
                    if(w==1||w==2){
                        var combat=new Combat(own?p:q);
                        ph.setCombat(combat);
                        if(ours>=1&&(e!=4||ours>=2))fight(combat,own,e,unit,pal,foes,p,q);
                    }
                    var sa=AbilityFactory.getAbility(triggers[kind],host);
                    sa.setActivatingPlayer(p);
                    MyRandom.setRandom(new Random(7));
                    boolean will=SpellApiToAi.Converter.get(sa).doTriggerNoCostWithSubs(p,sa,true).willingToPlay();
                    out.printf("T %d %d %d %d %d %d %d%n",kind,w,ours,e,shield,will?1:0,
                        will?encode(firstTarget(sa),all,p,q):-2);
                }
                // Change of Plans: AILogic$ DontPhaseOut keeps every creature.
                // Ripples of Potential, without the logic, phases out the first
                // of the remaining options each time.
                for(int logic=0;logic<2;logic++)
                for(int n=1;n<=3;n++){
                    var entries=List.of(registered("A"),registered("B"));
                    var rules=new GameRules(GameType.Constructed);
                    var game=new Game(entries,rules,new Match(rules,entries,"Prevent"));
                    var p=game.getPlayers().get(0);
                    game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,7);
                    var host=make(p,"Name:Host","ManaCost:2","Types:Instant","Oracle:Host.");
                    var pool=new CardCollection();
                    for(int i=0;i<n;i++)pool.add(body(p,"Unit",i+1,i+1));
                    p.getZone(ZoneType.Battlefield).setCards(pool);
                    var sa=AbilityFactory.getAbility("DB$ Phases | Defined$ Valid Creature.YouCtrl | AnyNumber$ True"
                        +(logic==0?" | AILogic$ DontPhaseOut":"")+" | SpellDescription$ Phase.",host);
                    sa.setActivatingPlayer(p);
                    var chosen=p.getController().chooseCardsForEffect(pool,sa,"",0,n,true,null);
                    out.printf("C %d %d %d%n",logic,n,chosen.size());
                }
            }
        }
    }
}
