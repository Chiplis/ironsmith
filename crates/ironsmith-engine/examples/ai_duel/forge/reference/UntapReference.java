// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.ability.AbilityUtils;
import forge.game.ability.ApiType;
import forge.game.card.Card;
import forge.game.combat.Combat;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.player.PlayerController.BinaryChoiceType;
import forge.game.spellability.SpellAbility;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

// UntapAi, UntapAllAi, RemoveFromCombatAi and the UntapOrLeaveTapped
// binary choice on synthetic boards.
// A rows: source (Kiora's Follower, Voltaic Key, Arbor Elf, Maze of Ith,
//   Spires of Orazca, Relentless Assault, Early Harvest, and an artifact
//   that untaps itself, untapped then tapped), opposing board, own board,
//   hand, window, profile, seed, decision, targets (indices into the opposing board, the own board, the
//   source on the battlefield and an added blocker, or P/Q for players) and
//   whether the Java AI tapped a land for mana before choosing.
// G rows: Gustcloak Sentinel's optional trigger.
// E rows: Endoskeleton's optional untap with a remembered pump target.
// L rows: the same choice for sources without AIUntapPreference whose
//   UntilUntaps effect is not a pump: Amber Prison's lock (k=0) and a
//   Blackstaff-style Animate (k=1).
public class UntapReference extends ControlReference {
    static Card make(Player owner,String... lines){
        var all=new ArrayList<>(List.of(lines));
        all.add("Oracle:Test.");
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(all),"TST",CardRarity.Common),owner);
    }

    static final String KIORA="A:AB$ Untap | Cost$ T | ValidTgts$ Permanent.Other | TgtPrompt$ Select another target permanent. | SpellDescription$ Untap another target permanent.";

    static Card mine(Player p,char k){
        var c=switch(k){
            case 'L','l'->LandReference.land(p,4);
            case 'R','r'->make(p,"Name:Rock","ManaCost:2","Types:Artifact","A:AB$ Mana | Cost$ T | Produced$ C | SpellDescription$ Add {C}.");
            case 'a'->make(p,"Name:Raider","ManaCost:3","Types:Creature","PT:3/3");
            case 'c'->CurveReference.card(p,2);
            case 'D'->make(p,"Name:Colossus","ManaCost:4","Types:Creature","PT:4/4",
                "R:Event$ Untap | ValidCard$ Card.Self | ValidStepTurnToController$ You | Layer$ CantHappen | Description$ This creature doesn't untap during your untap step.");
            case 'F'->make(p,"Name:Kiora's Follower","ManaCost:G U","Types:Creature Merfolk","PT:2/2",KIORA);
            case 'K'->make(p,"Name:Golem","ManaCost:2","Types:Artifact Creature Golem","PT:2/2");
            default->throw new AssertionError(k);
        };
        c.setSickness(false);
        c.setTapped(Character.isLowerCase(k)||"DFK".indexOf(k)>=0);
        return c;
    }

    static Card source(Player p,int k){
        return switch(k){
            case 0->make(p,"Name:Kiora's Follower","ManaCost:G U","Types:Creature Merfolk","PT:2/2",KIORA);
            case 1->make(p,"Name:Voltaic Key","ManaCost:1","Types:Artifact",
                "A:AB$ Untap | Cost$ 1 T | ValidTgts$ Artifact | SpellDescription$ Untap target artifact.");
            case 2->make(p,"Name:Arbor Elf","ManaCost:G","Types:Creature Elf Druid","PT:1/1",
                "A:AB$ Untap | Cost$ T | ValidTgts$ Forest | TgtPrompt$ Select target Forest | AILogic$ PoolExtraMana | SpellDescription$ Untap target Forest.");
            case 3->make(p,"Name:Maze of Ith","ManaCost:no cost","Types:Land",
                "A:AB$ Untap | Cost$ T | ValidTgts$ Creature.attacking | TgtPrompt$ Select target attacking creature | AILogic$ PreventCombatDamage | SubAbility$ DBPump | SpellDescription$ Untap target attacking creature.",
                "SVar:DBPump:DB$ Effect | ReplacementEffects$ RPrevent1,RPrevent2 | RememberObjects$ Targeted | ExileOnMoved$ Battlefield | SpellDescription$ Prevent all combat damage that would be dealt to and dealt by that creature this turn.",
                "SVar:RPrevent1:Event$ DamageDone | Prevent$ True | IsCombat$ True | ValidSource$ Card.IsRemembered | Description$ Prevent all combat damage that would be dealt to and dealt by that creature this turn.",
                "SVar:RPrevent2:Event$ DamageDone | Prevent$ True | IsCombat$ True | ValidTarget$ Card.IsRemembered | Description$ Prevent all combat damage that would be dealt to and dealt by that creature this turn. | Secondary$ True");
            case 4->make(p,"Name:Spires of Orazca","ManaCost:no cost","Types:Land",
                "A:AB$ Mana | Cost$ T | Produced$ C | Amount$ 1 | SpellDescription$ Add {C}.",
                "A:AB$ Untap | Cost$ T | ValidTgts$ Creature.attacking+OppCtrl | IsCurse$ True | TgtPrompt$ Select target attacking creature an opponent controls | SubAbility$ RemCombat | SpellDescription$ Untap target attacking creature an opponent controls and remove it from combat.",
                "SVar:RemCombat:DB$ RemoveFromCombat | Defined$ Targeted | AILogic$ RemoveBestAttacker");
            case 5->make(p,"Name:Relentless Assault","ManaCost:2 R R","Types:Sorcery",
                "A:SP$ UntapAll | ValidCards$ Creature.attackedThisTurn | SubAbility$ DBAddCombat | SpellDescription$ Untap all creatures that attacked this turn. After this main phase, there is an additional combat phase followed by an additional main phase.",
                "SVar:DBAddCombat:DB$ AddPhase | ExtraPhase$ Combat | FollowedBy$ Main2 | ConditionPhases$ Main1,Main2");
            case 7,8->make(p,"Name:Battery","ManaCost:2","Types:Artifact",
                "A:AB$ Mana | Cost$ T | Produced$ C | SpellDescription$ Add {C}.",
                "A:AB$ Untap | Cost$ 2 | Defined$ Self | SpellDescription$ Untap CARDNAME.");
            default->make(p,"Name:Early Harvest","ManaCost:1 G G","Types:Instant",
                "A:SP$ UntapAll | ControllerUntaps$ True | ValidTgts$ Player | ValidCards$ Land.Basic | SpellDescription$ Target player untaps all basic lands they control.");
        };
    }

    static Game game(){
        var entries=List.of(registered("A"),registered("B"));
        var rules=new GameRules(GameType.Constructed);
        var game=new Game(entries,rules,new Match(rules,entries,"Untap"));
        game.setAge(GameStage.Play);
        return game;
    }

    static PhaseType[] WINDOWS;

    static boolean ownTurn(int w){return w==0||w==1||w==4;}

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
        WINDOWS=new PhaseType[]{PhaseType.MAIN1,PhaseType.COMBAT_DECLARE_ATTACKERS,
            PhaseType.COMBAT_DECLARE_ATTACKERS,PhaseType.COMBAT_DECLARE_BLOCKERS,PhaseType.MAIN2,PhaseType.END_OF_TURN};
        var theirsList=List.of("-","2","24","B4");
        var mineList=List.of("-","L","l","lL","LLl","LLL","r","rl","a","ac","c","D","Dr","F","Fc","K","Kr","al");
        try(var out=new PrintWriter(args[1])){
            for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                var game=game();
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                for(int k=0;k<9;k++)
                for(String theirs:theirsList)
                for(String mine:mineList)
                for(String hand:k==2?List.of("-","3","4"):List.of("-"))
                for(int w=0;w<WINDOWS.length;w++){
                    // The sorcery is offered only in its controller's main phases.
                    if(k==5&&w!=0&&w!=4)continue;
                    for(int seed=0;seed<4;seed++){
                        game.getPhaseHandler().devModeSet(WINDOWS[w],ownTurn(w)?p:q,false,7);
                        p.getManaPool().resetPool();
                        boolean field=k<5||k>6;
                        var opp=new ArrayList<Card>();
                        for(char c:theirs.toCharArray())if(c!='-'){
                            var x=CurveReference.card(q,c=='B'?5:c-'0');
                            x.setSickness(false);
                            opp.add(x);
                        }
                        var own=new ArrayList<Card>();
                        for(char c:mine.toCharArray())if(c!='-')own.add(mine(p,c));
                        var host=source(p,k);
                        host.setSickness(false);
                        host.setTapped(k==8);
                        var cards=new ArrayList<Card>(own);
                        if(field)cards.add(host);
                        Card blocker=null;
                        if(w==3&&theirs.contains("B")){
                            blocker=CurveReference.card(p,1);
                            blocker.setSickness(false);
                            cards.add(blocker);
                        }
                        q.getZone(ZoneType.Battlefield).setCards(opp);
                        p.getZone(ZoneType.Battlefield).setCards(cards);
                        var inHand=new ArrayList<Card>();
                        if(!field)inHand.add(host);
                        if(!hand.equals("-"))inHand.add(CurveReference.card(p,hand.charAt(0)-'0'));
                        p.getZone(ZoneType.Hand).setCards(inHand);
                        q.getZone(ZoneType.Hand).setCards(List.of());
                        var all=new ArrayList<Card>(opp);
                        all.addAll(cards);
                        if(w==1){
                            var combat=new Combat(p);
                            game.getPhaseHandler().setCombat(combat);
                            for(var c:own)if(c.getName().equals("Raider"))combat.addAttacker(c,q);
                        }
                        if(w==1||w==4){
                            for(var c:own)if(c.getName().equals("Raider"))c.getDamageHistory().setCreatureAttackedThisCombat(q,0);
                        }
                        if(w==2||w==3){
                            var combat=new Combat(q);
                            game.getPhaseHandler().setCombat(combat);
                            for(var c:opp){c.setTapped(true);combat.addAttacker(c,p);}
                            if(blocker!=null){var b=opp.get(theirs.indexOf('B'));combat.addBlocker(b,blocker);combat.setBlocked(b,true);}
                        }
                        game.getAction().checkStaticAbilities();
                        var sa=host.getSpellAbilities().stream().filter(a->a.getApi()==ApiType.Untap||a.getApi()==ApiType.UntapAll).findFirst().get();
                        sa.setActivatingPlayer(p);
                        sa.resetTargets();
                        MyRandom.setRandom(new Random(seed));
                        boolean play=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
                        var chosen=new StringBuilder();
                        if(play){
                            for(var t:sa.getTargets()){
                                if(chosen.length()>0)chosen.append(',');
                                if(t instanceof Player who)chosen.append(who==p?"P":"Q");
                                else chosen.append(all.indexOf((Card)t));
                            }
                        }
                        out.printf("A %d %s %s %s %d %s %d %d %s %d%n",k,theirs,mine,hand,w,mode,seed,play?1:0,
                            chosen.length()==0?"-":chosen,p.getManaPool().totalMana()>0?1:0);
                    }
                }
                // Gustcloak Sentinel: untap it and remove it from combat.
                for(int tapped=0;tapped<2;tapped++)
                for(int w=0;w<WINDOWS.length;w++)
                for(int seed=0;seed<4;seed++){
                    game.getPhaseHandler().devModeSet(WINDOWS[w],ownTurn(w)?p:q,false,7);
                    var host=make(p,"Name:Gustcloak Sentinel","ManaCost:2 W W","Types:Creature Human Soldier","PT:3/3",
                        "T:Mode$ AttackerBlocked | ValidCard$ Card.Self | Execute$ TrigUntapRemove | TriggerZones$ Battlefield | OptionalDecider$ You | TriggerDescription$ Whenever CARDNAME becomes blocked, you may untap it and remove it from combat.",
                        "SVar:TrigUntapRemove:DB$ Untap | SubAbility$ DBRemoveCombat",
                        "SVar:DBRemoveCombat:DB$ RemoveFromCombat");
                    host.setSickness(false);
                    host.setTapped(tapped==1);
                    p.getZone(ZoneType.Battlefield).setCards(List.of(host));
                    q.getZone(ZoneType.Battlefield).setCards(List.of());
                    var sa=host.getTriggers().get(0).ensureAbility();
                    sa.setActivatingPlayer(p);
                    MyRandom.setRandom(new Random(seed));
                    boolean play=((PlayerControllerAi)p.getController()).getAi().doTrigger(sa,false);
                    out.printf("G %d %d %s %d %d%n",tapped,w,mode,seed,play?1:0);
                }
                // Endoskeleton: a remembered target from its own pump.
                game.getPhaseHandler().devModeSet(PhaseType.UNTAP,p,false,7);
                for(int rem=0;rem<5;rem++)
                for(String others:List.of("-","1","2","3","4","5","24"))
                for(int seed=0;seed<4;seed++){
                    var endo=make(p,"Name:Endoskeleton","ManaCost:2","Types:Artifact",
                        "K:You may choose not to untap CARDNAME during your untap step.",
                        "A:AB$ Pump | Cost$ 2 T | ValidTgts$ Creature | NumDef$ +3 | Duration$ UntilUntaps | AILogic$ ContinuousBonus | SpellDescription$ Target creature gets +0/+3 for as long as CARDNAME remains tapped.",
                        "SVar:AIUntapPreference:BetterTgtThanRemembered");
                    var cards=new ArrayList<Card>();
                    cards.add(endo);
                    for(char c:others.toCharArray())if(c!='-'){var x=CurveReference.card(p,c-'0');x.setSickness(false);cards.add(x);}
                    Card target=null;
                    if(rem>0){
                        target=CurveReference.card(rem==4?q:p,rem==2?4:2);
                        target.setSickness(false);
                        if(rem!=4)cards.add(target);
                    }
                    p.getZone(ZoneType.Battlefield).setCards(cards);
                    q.getZone(ZoneType.Battlefield).setCards(rem==4?List.of(target):List.of());
                    p.getZone(ZoneType.Graveyard).setCards(List.of());
                    game.getAction().checkStaticAbilities();
                    endo.setTapped(true);
                    if(target!=null){
                        var sa=endo.getSpellAbilities().stream().filter(a->a.getApi()==ApiType.Pump).findFirst().get();
                        sa.setActivatingPlayer(p);
                        sa.resetTargets();
                        sa.getTargets().add(target);
                        AbilityUtils.resolve(sa);
                        if(rem==3)game.getAction().moveToGraveyard(target,null);
                        game.getAction().checkStaticAbilities();
                    }
                    boolean defaultChoice=true;
                    for(var t:endo.getGainControlTargets())if(t.isInPlay())defaultChoice=false;
                    MyRandom.setRandom(new Random(seed));
                    boolean untap=p.getController().chooseBinary(new SpellAbility.EmptySa(endo,p),"Untap?",BinaryChoiceType.UntapOrLeaveTapped,defaultChoice);
                    out.printf("E %d %s %s %d %d%n",rem,others,mode,seed,untap?1:0);
                }
                // Locks and animations with no AIUntapPreference: Amber Prison
                // (Tap + Effect lock) and a Blackstaff-style Animate.
                for(int k=0;k<2;k++)
                for(int rem=1;rem<5;rem++)
                for(String others:List.of("-","2","5"))
                for(int seed=0;seed<2;seed++){
                    if(k==1&&(rem==2||rem==4))continue;
                    var src=k==0?make(p,"Name:Amber Prison","ManaCost:4","Types:Artifact",
                        "K:You may choose not to untap CARDNAME during your untap step.",
                        "A:AB$ Tap | Cost$ 4 T | ValidTgts$ Artifact,Creature,Land | SubAbility$ DBEffect | SpellDescription$ Tap target artifact, creature, or land. That permanent doesn't untap during its controller's untap step for as long as CARDNAME remains tapped.",
                        "SVar:DBEffect:DB$ Effect | IsCurse$ True | ReplacementEffects$ DontUntap | Duration$ UntilUntaps | RememberObjects$ Targeted | ExileOnMoved$ Battlefield",
                        "SVar:DontUntap:Event$ Untap | ValidCard$ Card.IsRemembered | ValidStepTurnToController$ You | Layer$ CantHappen | Description$ That permanent doesn't untap during its controller's untap step for as long as EFFECTSOURCE remains tapped.")
                        :make(p,"Name:Blackstaff","ManaCost:3","Types:Artifact",
                        "K:You may choose not to untap CARDNAME during your untap step.",
                        "A:AB$ Animate | Cost$ 1 U T | ValidTgts$ Artifact.Other+!token+YouCtrl | Duration$ UntilUntaps | Power$ 4 | Toughness$ 4 | Types$ Creature | SpellDescription$ Another target nontoken artifact you control becomes a 4/4 artifact creature for as long as CARDNAME remains tapped.");
                    var cards=new ArrayList<Card>();
                    cards.add(src);
                    for(char c:others.toCharArray())if(c!='-'){var x=CurveReference.card(p,c-'0');x.setSickness(false);cards.add(x);}
                    Card target=k==1?mine(p,'R'):CurveReference.card(rem==4?q:p,rem==2?4:2);
                    target.setSickness(false);
                    if(rem!=4)cards.add(target);
                    p.getZone(ZoneType.Battlefield).setCards(cards);
                    q.getZone(ZoneType.Battlefield).setCards(rem==4?List.of(target):List.of());
                    p.getZone(ZoneType.Graveyard).setCards(List.of());
                    game.getAction().checkStaticAbilities();
                    src.setTapped(true);
                    var sa=src.getSpellAbilities().get(0);
                    sa.setActivatingPlayer(p);
                    sa.resetTargets();
                    sa.getTargets().add(target);
                    AbilityUtils.resolve(sa);
                    if(rem==3)game.getAction().moveToGraveyard(target,null);
                    game.getAction().checkStaticAbilities();
                    boolean defaultChoice=true;
                    for(var t:src.getGainControlTargets())if(t.isInPlay())defaultChoice=false;
                    MyRandom.setRandom(new Random(seed));
                    boolean untap=p.getController().chooseBinary(new SpellAbility.EmptySa(src,p),"Untap?",BinaryChoiceType.UntapOrLeaveTapped,defaultChoice);
                    out.printf("L %d %d %s %s %d %d%n",k,rem,others,mode,seed,untap?1:0);
                }
            }
        }
    }
}
