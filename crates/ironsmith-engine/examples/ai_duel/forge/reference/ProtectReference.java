// SPDX-License-Identifier: GPL-3.0-or-later
// ProtectAi and ProtectAllAi: Gods Willing, Apostle's Blessing, Mother of
// Runes, Akroma's Blessing and a choice-of-color mass grant against
// removal on the stack, combat and an unblockable attack in main 1, then
// Giver of Runes (ValidTgts$ Creature.Other), Knight of Dawn (Defined$
// Self) and the color a mandatory trigger picks for its target in combat.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.ability.AbilityFactory;
import forge.game.ability.ApiType;
import forge.game.ability.effects.ProtectEffect;
import forge.game.card.Card;
import forge.game.combat.Combat;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.spellability.SpellAbility;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class ProtectReference extends ControlReference {
    static final String[][] CARDS={
        {"Name:Gods Willing","ManaCost:W","Types:Instant",
            "A:SP$ Protection | ValidTgts$ Creature.YouCtrl | TgtPrompt$ Select target creature you control | Gains$ Choice | Choices$ AnyColor | SubAbility$ DBScry | SpellDescription$ Protect.",
            "SVar:DBScry:DB$ Scry | ScryNum$ 1","Oracle:Protect."},
        {"Name:Apostle's Blessing","ManaCost:1 WP","Types:Instant",
            "A:SP$ Protection | ValidTgts$ Creature.YouCtrl,Artifact.YouCtrl | TgtPrompt$ Select target artifact or creature you control | Gains$ Choice | Choices$ AnyColor,Artifact | SpellDescription$ Protect.",
            "Oracle:Protect."},
        {"Name:Mother of Runes","ManaCost:W","Types:Creature Human Cleric","PT:1/1",
            "A:AB$ Protection | Cost$ T | ValidTgts$ Creature.YouCtrl | TgtPrompt$ Select target creature you control | Gains$ Choice | Choices$ AnyColor | SpellDescription$ Protect.",
            "Oracle:Protect."},
        {"Name:Akroma's Blessing","ManaCost:2 W","Types:Instant","K:Cycling:W",
            "A:SP$ ChooseColor | Defined$ You | AILogic$ MostProminentAttackers | SubAbility$ DBProtection | SpellDescription$ Protect.",
            "SVar:DBProtection:DB$ ProtectionAll | ValidCards$ Creature.YouCtrl | Gains$ ChosenColor","Oracle:Protect."},
        {"Name:Shelter All","ManaCost:2 W","Types:Instant",
            "A:SP$ ProtectionAll | ValidCards$ Creature.YouCtrl | Gains$ Choice | Choices$ AnyColor | SpellDescription$ Protect.",
            "Oracle:Protect."},
    };
    // Threats cast by the opponent at our 3/3: none, 3 red damage, black
    // destroy, 1 red damage, white exile.
    static final String[][] THREATS={
        null,
        {"Name:Threat","ManaCost:R","Types:Instant","A:SP$ DealDamage | ValidTgts$ Creature | NumDmg$ 3 | SpellDescription$ Hit.","Oracle:Hit."},
        {"Name:Threat","ManaCost:B","Types:Instant","A:SP$ Destroy | ValidTgts$ Creature | SpellDescription$ Hit.","Oracle:Hit."},
        {"Name:Threat","ManaCost:R","Types:Instant","A:SP$ DealDamage | ValidTgts$ Creature | NumDmg$ 1 | SpellDescription$ Hit.","Oracle:Hit."},
        {"Name:Threat","ManaCost:W","Types:Instant","A:SP$ ChangeZone | ValidTgts$ Creature | Origin$ Battlefield | Destination$ Exile | SpellDescription$ Hit.","Oracle:Hit."},
    };

    static Card make(Player owner,String... lines){
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of(lines)),"TST",CardRarity.Common),owner);
    }

    static final String[] GIVER={"Name:Giver of Runes","ManaCost:W","Types:Creature Kor Cleric","PT:1/2",
        "A:AB$ Protection | Cost$ T | ValidTgts$ Creature.Other+YouCtrl | TgtPrompt$ Select target creature you control | Gains$ Choice | Choices$ AnyColor,colorless | SpellDescription$ Protect.",
        "Oracle:Protect."};
    static final String[] KNIGHT={"Name:Knight of Dawn","ManaCost:1 W W","Types:Creature Human Knight","PT:2/2","K:First Strike",
        "A:AB$ Protection | Cost$ W W | Defined$ Self | Gains$ Choice | Choices$ AnyColor | SpellDescription$ Protect.",
        "Oracle:Protect."};

    // Opposing creatures: none, green 4/4, black 4/4, artifact 4/4,
    // green 1/1, then a green 2/2 with a black 2/2, then a green 2/2 with
    // three black 2/2s (only the green one fights).
    static List<Card> enemies(Player q,int e){
        var list=new ArrayList<Card>();
        switch(e){
            case 1->list.add(make(q,"Name:Enemy","ManaCost:3 G","Types:Creature Beast","PT:4/4","Oracle:Enemy."));
            case 2->list.add(make(q,"Name:Enemy","ManaCost:3 B","Types:Creature Horror","PT:4/4","Oracle:Enemy."));
            case 3->list.add(make(q,"Name:Enemy","ManaCost:4","Types:Artifact Creature Golem","PT:4/4","Oracle:Enemy."));
            case 4->list.add(make(q,"Name:Enemy","ManaCost:G","Types:Creature Elf","PT:1/1","Oracle:Enemy."));
            case 5->{
                list.add(make(q,"Name:Enemy","ManaCost:1 G","Types:Creature Bear","PT:2/2","Oracle:Enemy."));
                list.add(make(q,"Name:Enemy","ManaCost:1 B","Types:Creature Rat","PT:2/2","Oracle:Enemy."));
            }
            case 6->{
                list.add(make(q,"Name:Enemy","ManaCost:1 G","Types:Creature Bear","PT:2/2","Oracle:Enemy."));
                for(int i=0;i<3;i++)list.add(make(q,"Name:Enemy","ManaCost:1 B","Types:Creature Rat","PT:2/2","Oracle:Enemy."));
            }
            default->{}
        }
        return list;
    }

    // The main section's combat: `unit` attacks (blocked in our declare
    // blockers step) or blocks the first opposing creature.
    static void fight(Game game,int w,boolean own,Player p,Player q,Card unit,List<Card> foes,int e){
        if(w<2||w>4)return;
        var combat=new Combat(own?p:q);
        game.getPhaseHandler().setCombat(combat);
        if(own){
            combat.addAttacker(unit,q);
            if(w==3&&!foes.isEmpty()){
                for(var f:e==6?foes.subList(0,1):foes)combat.addBlocker(unit,f);
                combat.setBlocked(unit,true);
            }
        }else if(!foes.isEmpty()){
            var a=foes.get(0);
            combat.addAttacker(a,p);
            combat.addBlocker(a,unit);
            combat.setBlocked(a,true);
        }
    }

    static SpellAbility protection(Card card){
        for(var a:card.getSpellAbilities())if(a.getApi()==ApiType.Protection)return a;
        return null;
    }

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
        var windows=List.of(PhaseType.MAIN1,PhaseType.MAIN1,PhaseType.COMBAT_DECLARE_ATTACKERS,
            PhaseType.COMBAT_DECLARE_BLOCKERS,PhaseType.COMBAT_DECLARE_BLOCKERS,PhaseType.MAIN2);
        try(var out=new PrintWriter(args[1])){
            for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                for(int k=0;k<CARDS.length;k++)
                for(int w=0;w<windows.size();w++)
                for(int t=0;t<THREATS.length;t++)
                for(int e=0;e<=5;e++)
                for(int life:new int[]{4,20})
                for(int seed=0;seed<4;seed++){
                    var entries=List.of(registered("A"),registered("B"));
                    var rules=new GameRules(GameType.Constructed);
                    var game=new Game(entries,rules,new Match(rules,entries,"Protect"));
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    boolean own=w!=0&&w!=4;
                    var ph=game.getPhaseHandler();
                    ph.devModeSet(windows.get(w),own?p:q,false,7);
                    q.setLife(life,null);
                    var unit=make(p,"Name:Unit","ManaCost:3","Types:Creature Soldier","PT:3/3","Oracle:Unit.");
                    var mine=new ArrayList<Card>(List.of(unit));
                    var card=make(p,CARDS[k]);
                    if(k==2){
                        mine.add(card);
                    }else{
                        p.getZone(ZoneType.Hand).setCards(List.of(card));
                    }
                    p.getZone(ZoneType.Battlefield).setCards(mine);
                    var foes=enemies(q,e);
                    q.getZone(ZoneType.Battlefield).setCards(foes);
                    for(var c:mine)c.setSickness(false);
                    for(var c:foes)c.setSickness(false);
                    if(w>=2&&w<=4){
                        var combat=new Combat(own?p:q);
                        ph.setCombat(combat);
                        if(own){
                            combat.addAttacker(unit,q);
                            if(w==3&&!foes.isEmpty()){
                                for(var f:foes)combat.addBlocker(unit,f);
                                combat.setBlocked(unit,true);
                            }
                        }else if(!foes.isEmpty()){
                            var a=foes.get(0);
                            combat.addAttacker(a,p);
                            combat.addBlocker(a,unit);
                            combat.setBlocked(a,true);
                        }
                    }
                    if(THREATS[t]!=null){
                        var host=make(q,THREATS[t]);
                        var threat=host.getFirstSpellAbility();
                        threat.setActivatingPlayer(q);
                        threat.getTargets().add(unit);
                        game.getStack().add(threat);
                    }
                    SpellAbility sa=null;
                    for(var a:card.getSpellAbilities()){
                        if(a.getApi()==ApiType.Protection||a.getApi()==ApiType.ProtectionAll||a.getApi()==ApiType.ChooseColor)sa=a;
                    }
                    sa.setActivatingPlayer(p);
                    MyRandom.setRandom(new Random(seed));
                    var decision=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                    int target=-1;
                    if(decision.willingToPlay()&&sa.usesTargeting())target=mine.indexOf(sa.getTargets().getFirstTargetedCard());
                    int next=MyRandom.getRandom().nextInt(100);
                    String choice="-";
                    if(decision.willingToPlay()&&sa.getApi()==ApiType.Protection){
                        // The choice is made while the spell resolves above the threat.
                        // An activated ability resolves as the fresh copy on the stack.
                        game.getStack().add(sa);
                        var resolving=game.getStack().peekAbility();
                        choice=p.getController().chooseProtectionType("",resolving,ProtectEffect.getProtectionList(resolving));
                    }
                    out.printf("%s %d %d %d %d %d %d %d %d %d %s%n",mode,k,w,t,e,life,seed,
                        decision.willingToPlay()?1:0,target,next,choice);
                }
                if(!mode.equals("Default"))continue;
                // Mandatory triggers: ProtectAi.protectMandatoryTarget.
                for(int w=0;w<windows.size();w++)
                for(int e=0;e<=5;e++)
                for(int ours=0;ours<4;ours++){
                    var entries=List.of(registered("A"),registered("B"));
                    var rules=new GameRules(GameType.Constructed);
                    var game=new Game(entries,rules,new Match(rules,entries,"Protect"));
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    boolean own=w!=0&&w!=4;
                    game.getPhaseHandler().devModeSet(windows.get(w),own?p:q,false,7);
                    var host=make(p,"Name:Host","ManaCost:2","Types:Artifact","Oracle:Host.");
                    var mine=new ArrayList<Card>();
                    if(ours==1||ours==2)mine.add(make(p,"Name:Unit","ManaCost:3","Types:Creature Soldier","PT:3/3","Oracle:Unit."));
                    if(ours>=2)mine.add(make(p,"Name:Small","ManaCost:1","Types:Creature Soldier","PT:1/1","K:Protection from white","K:Protection from blue","K:Protection from black","K:Protection from red","K:Protection from green","Oracle:Small."));
                    var all=new ArrayList<Card>(mine);
                    mine.add(host);
                    p.getZone(ZoneType.Battlefield).setCards(mine);
                    var foes=enemies(q,e);
                    q.getZone(ZoneType.Battlefield).setCards(foes);
                    all.addAll(foes);
                    var sa=AbilityFactory.getAbility("DB$ Protection | ValidTgts$ Creature | TgtPrompt$ Select target creature | Gains$ Choice | Choices$ AnyColor | SpellDescription$ Protect.",host);
                    sa.setActivatingPlayer(p);
                    MyRandom.setRandom(new Random(7));
                    boolean will=SpellApiToAi.Converter.get(sa).doTriggerNoCostWithSubs(p,sa,true).willingToPlay();
                    out.printf("T %d %d %d %d %d%n",w,e,ours,will?1:0,
                        will?all.indexOf(sa.getTargets().getFirstTargetedCard()):-2);
                }
                // Giver of Runes in our first main phase: getProtectCreatures
                // rolls for Giver before ValidTgts drops it.
                for(int o=0;o<2;o++)
                for(int e=0;e<=6;e++)
                for(int life:new int[]{4,20})
                for(int seed=0;seed<4;seed++){
                    var entries=List.of(registered("A"),registered("B"));
                    var rules=new GameRules(GameType.Constructed);
                    var game=new Game(entries,rules,new Match(rules,entries,"Protect"));
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,7);
                    q.setLife(life,null);
                    var unit=make(p,"Name:Unit","ManaCost:3","Types:Creature Soldier","PT:3/3","Oracle:Unit.");
                    var giver=make(p,GIVER);
                    var mine=o==0?List.of(giver,unit):List.of(unit,giver);
                    p.getZone(ZoneType.Battlefield).setCards(mine);
                    var foes=enemies(q,e);
                    q.getZone(ZoneType.Battlefield).setCards(foes);
                    for(var c:mine)c.setSickness(false);
                    for(var c:foes)c.setSickness(false);
                    var sa=protection(giver);
                    sa.setActivatingPlayer(p);
                    MyRandom.setRandom(new Random(seed));
                    boolean will=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
                    int target=will?mine.indexOf(sa.getTargets().getFirstTargetedCard()):-1;
                    int next=MyRandom.getRandom().nextInt(100);
                    String choice="-";
                    if(will){
                        game.getStack().add(sa);
                        var resolving=game.getStack().peekAbility();
                        choice=p.getController().chooseProtectionType("",resolving,ProtectEffect.getProtectionList(resolving));
                    }
                    out.printf("G %d %d %d %d %d %d %d %s%n",o,e,life,seed,will?1:0,target,next,choice);
                }
                // Knight of Dawn: a Defined$ Self grant has no target card.
                for(int w=0;w<windows.size();w++)
                for(int t=0;t<THREATS.length;t++)
                for(int e=0;e<=6;e++)
                for(int seed=0;seed<4;seed++){
                    var entries=List.of(registered("A"),registered("B"));
                    var rules=new GameRules(GameType.Constructed);
                    var game=new Game(entries,rules,new Match(rules,entries,"Protect"));
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    boolean own=w!=0&&w!=4;
                    game.getPhaseHandler().devModeSet(windows.get(w),own?p:q,false,7);
                    var knight=make(p,KNIGHT);
                    p.getZone(ZoneType.Battlefield).setCards(List.of(knight));
                    var foes=enemies(q,e);
                    q.getZone(ZoneType.Battlefield).setCards(foes);
                    knight.setSickness(false);
                    for(var c:foes)c.setSickness(false);
                    fight(game,w,own,p,q,knight,foes,e);
                    if(THREATS[t]!=null){
                        var host=make(q,THREATS[t]);
                        var threat=host.getFirstSpellAbility();
                        threat.setActivatingPlayer(q);
                        threat.getTargets().add(knight);
                        game.getStack().add(threat);
                    }
                    var sa=protection(knight);
                    sa.setActivatingPlayer(p);
                    MyRandom.setRandom(new Random(seed));
                    boolean will=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
                    int next=MyRandom.getRandom().nextInt(100);
                    game.getStack().add(sa);
                    var resolving=game.getStack().peekAbility();
                    String choice=p.getController().chooseProtectionType("",resolving,ProtectEffect.getProtectionList(resolving));
                    out.printf("D %d %d %d %d %d %d %s%n",w,t,e,seed,will?1:0,next,choice);
                }
                // A mandatory trigger's target decides the color in combat.
                for(int w=0;w<windows.size();w++)
                for(int e=0;e<=6;e++){
                    var entries=List.of(registered("A"),registered("B"));
                    var rules=new GameRules(GameType.Constructed);
                    var game=new Game(entries,rules,new Match(rules,entries,"Protect"));
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    boolean own=w!=0&&w!=4;
                    game.getPhaseHandler().devModeSet(windows.get(w),own?p:q,false,7);
                    var host=make(p,"Name:Host","ManaCost:2","Types:Artifact","Oracle:Host.");
                    var unit=make(p,"Name:Unit","ManaCost:3","Types:Creature Soldier","PT:3/3","Oracle:Unit.");
                    p.getZone(ZoneType.Battlefield).setCards(List.of(unit,host));
                    var foes=enemies(q,e);
                    q.getZone(ZoneType.Battlefield).setCards(foes);
                    unit.setSickness(false);
                    for(var c:foes)c.setSickness(false);
                    fight(game,w,own,p,q,unit,foes,e);
                    var all=new ArrayList<Card>(List.of(unit));
                    all.addAll(foes);
                    var sa=AbilityFactory.getAbility("DB$ Protection | ValidTgts$ Creature | TgtPrompt$ Select target creature | Gains$ Choice | Choices$ AnyColor | SpellDescription$ Protect.",host);
                    sa.setActivatingPlayer(p);
                    MyRandom.setRandom(new Random(7));
                    boolean will=SpellApiToAi.Converter.get(sa).doTriggerNoCostWithSubs(p,sa,true).willingToPlay();
                    int target=will?all.indexOf(sa.getTargets().getFirstTargetedCard()):-2;
                    String choice=will?p.getController().chooseProtectionType("",sa,ProtectEffect.getProtectionList(sa)):"-";
                    out.printf("C %d %d %d %d %s%n",w,e,will?1:0,target,choice);
                }
            }
        }
    }
}
