// SPDX-License-Identifier: GPL-3.0-or-later
// DelayedTriggerAi, ImmediateTriggerAi and the AIPriorityModifier and
// EndOfTurnLeavePlay terms of ComputerUtilAbility.saEvaluator.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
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

public class DelayedTriggerReference extends ControlReference {
    static final String COPY="A:SP$ DelayedTrigger | AILogic$ SpellCopy | Execute$ EffTrigCopy | ThisTurn$ True | Mode$ SpellCast | ValidCard$ Instant,Sorcery | ValidActivatingPlayer$ You";

    static Card make(Player owner,List<String> lines){
        var all=new ArrayList<>(lines);
        all.add("Oracle:Test.");
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(all),"TST",CardRarity.Common),owner);
    }

    // Hosts and hand cards, keyed by a letter.
    static Card card(Player owner,char k){
        return switch(k){
            case 'd'->make(owner,List.of("Name:Doublecast","ManaCost:R R","Types:Sorcery",
                COPY+" | SpellDescription$ Copy.",
                "SVar:EffTrigCopy:DB$ CopySpellAbility | Defined$ TriggeredSpellAbility | MayChooseTarget$ True",
                "SVar:AIPriorityModifier:9"));
            case 'h'->make(owner,List.of("Name:Howl of the Horde","ManaCost:2 R","Types:Sorcery",
                COPY+" | SubAbility$ DBEffect | SpellDescription$ Copy.",
                "SVar:DBEffect:DB$ DelayedTrigger | AILogic$ SpellCopy | Execute$ EffTrigCopy | ThisTurn$ True | Mode$ SpellCast | ValidCard$ Instant,Sorcery | ValidActivatingPlayer$ You | ConditionCheckSVar$ RaidTest | SpellDescription$ Raid copy.",
                "SVar:RaidTest:Count$AttackersDeclared",
                "SVar:EffTrigCopy:DB$ CopySpellAbility | Defined$ TriggeredSpellAbility | MayChooseTarget$ True",
                "SVar:AIPriorityModifier:9"));
            case 'B'->make(owner,List.of("Name:Bolt","ManaCost:R","Types:Instant",
                "A:SP$ DealDamage | ValidTgts$ Any | NumDmg$ 3 | SpellDescription$ Deal 3 damage."));
            case 'S'->make(owner,List.of("Name:Study","ManaCost:1 R","Types:Sorcery",
                "A:SP$ Draw | NumCards$ 2 | SpellDescription$ Draw two cards."));
            case 'X'->make(owner,List.of("Name:Epiphany","ManaCost:4 R","Types:Sorcery",
                "A:SP$ Draw | NumCards$ 2 | SpellDescription$ Draw two cards."));
            case 'R'->make(owner,List.of("Name:Echo","ManaCost:1 R","Types:Instant","K:Rebound",
                "A:SP$ Draw | NumCards$ 2 | SpellDescription$ Draw two cards."));
            case 'K'->make(owner,List.of("Name:Bear","ManaCost:1 R","Types:Creature","PT:2/2"));
            case 'C'->card(owner,'d');
            case 'H'->card(owner,'h');
            case 'L'->make(owner,List.of("Name:Ball Lightning","ManaCost:R R R","Types:Creature Elemental","PT:6/1","K:Trample","K:Haste",
                "T:Mode$ Phase | Phase$ End of Turn | TriggerZones$ Battlefield | Execute$ TrigSac | TriggerDescription$ Sacrifice.",
                "SVar:TrigSac:DB$ Sacrifice | SacValid$ Self",
                "A:AB$ Pump | Cost$ 1 | Defined$ Self | NumAtt$ +1 | SpellDescription$ Pump.",
                "SVar:EndOfTurnLeavePlay:True"));
            case 'F'->make(owner,List.of("Name:Firebrand","ManaCost:R R R","Types:Creature Elemental","PT:6/1","K:Trample","K:Haste",
                "A:AB$ Pump | Cost$ 1 | Defined$ Self | NumAtt$ +1 | SpellDescription$ Pump."));
            case 'P'->make(owner,List.of("Name:Probe","ManaCost:1 R","Types:Sorcery",
                "A:SP$ DelayedTrigger | Mode$ Phase | Phase$ End of Turn | Execute$ TrigDraw | SpellDescription$ Draw later.",
                "SVar:TrigDraw:DB$ Draw | NumCards$ 2"));
            case 'Q'->make(owner,List.of("Name:Probe","ManaCost:1 R","Types:Sorcery",
                "A:SP$ DelayedTrigger | Mode$ Phase | Phase$ End of Turn | Execute$ TrigDamage | SpellDescription$ Damage later.",
                "SVar:TrigDamage:DB$ DealDamage | Defined$ Player.Opponent | NumDmg$ 3"));
            default->throw new AssertionError(k);
        };
    }

    static Game game(){
        var entries=List.of(registered("A"),registered("B"));
        var rules=new GameRules(GameType.Constructed);
        var game=new Game(entries,rules,new Match(rules,entries,"Delayed"));
        game.setAge(GameStage.Play);
        for(var who:game.getPlayers()){
            var lib=new ArrayList<Card>();
            for(int i=0;i<20;i++)lib.add(LandReference.land(who,3));
            who.getZone(ZoneType.Library).setCards(lib);
        }
        return game;
    }

    static void lands(Player p,List<Card> field,int n){
        for(int i=0;i<n;i++)field.add(LandReference.land(p,3));
    }

    // 0: own main 1, 1: opponent's end step, 2: opponent's declare
    // attackers with its creature attacking, 3: opponent's main 1 (the S
    // profile puts the opponent's Bolt at us on the stack).
    static void window(Game game,Player p,Player q,int w,Card attacker){
        var ph=game.getPhaseHandler();
        ph.devModeSet(w==0||w==3?PhaseType.MAIN1:w==1?PhaseType.END_OF_TURN:PhaseType.COMBAT_DECLARE_ATTACKERS,w==0?p:q,false,6);
        if(w==2){
            var combat=new Combat(q);
            ph.setCombat(combat);
            combat.addAttacker(attacker,p);
        }
    }

    static Card enemy(Player q){
        var c=fixture(q,false,2,2,"");
        c.setSickness(false);
        return c;
    }

    // The AI's own menu sets the activating player of every hand card.
    static void activators(Player p){
        for(Card c:p.getCardsIn(ZoneType.Hand))for(var sa:c.getSpellAbilities())sa.setActivatingPlayer(p);
    }

    static SpellAbility first(Card c){
        var sa=c.getFirstSpellAbility();
        sa.setActivatingPlayer(c.getController());
        return sa;
    }

    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        for(String t:LandReference.names)CardType.Constant.BASIC_TYPES.add(t);
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        try(var out=new PrintWriter(args[1])){
            for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                // SpellCopy: Doublecast and Howl of the Horde.
                for(char host:"dh".toCharArray())for(String hand:List.of("-","B","S","X","R","K","C","H"))
                for(int n=2;n<=6;n++)for(int w=0;w<4;w++)for(int seed=0;seed<4;seed++){
                    var game=game();
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    var h=card(p,host);
                    var cards=new ArrayList<Card>(List.of(h));
                    for(char k:hand.toCharArray())if(k!='-')cards.add(card(p,k));
                    p.getZone(ZoneType.Hand).setCards(cards);
                    var field=new ArrayList<Card>();
                    lands(p,field,n);
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    var foe=enemy(q);
                    q.getZone(ZoneType.Battlefield).setCards(List.of(foe));
                    window(game,p,q,w,foe);
                    if(w==3){
                        var bolt=card(q,'B');
                        q.getZone(ZoneType.Hand).setCards(List.of(bolt));
                        var cast=first(bolt);
                        cast.getTargets().add(p);
                        game.getStack().add(cast);
                    }
                    var sa=first(h);
                    activators(p);
                    MyRandom.setRandom(new Random(seed));
                    boolean play=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
                    out.printf("S %s %c %s %d %d %d %d%n",mode,host,hand,n,w,seed,play?1:0);
                }
                // NarsetRebound: the -2 of Narset Transcendent.
                for(String hand:List.of("-","B","S","X","R","K"))
                for(int n=0;n<=4;n+=2)for(int w=0;w<3;w++)for(int seed=0;seed<4;seed++){
                    var game=game();
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    var narset=make(p,List.of("Name:Narset Transcendent","ManaCost:2 W U","Types:Legendary Planeswalker Narset","Loyalty:6",
                        "A:AB$ DelayedTrigger | Cost$ SubCounter<2/LOYALTY> | Planeswalker$ True | AILogic$ NarsetRebound | Stackable$ False | Mode$ SpellCast | ValidCard$ Instant.wasCastFromYourHand,Sorcery.wasCastFromYourHand | ValidActivatingPlayer$ You | Execute$ AddRebound | SpellDescription$ Rebound.",
                        "SVar:AddRebound:DB$ Pump | Defined$ TriggeredCard | KW$ Rebound | PumpZone$ Stack"));
                    var field=new ArrayList<Card>(List.of(narset));
                    lands(p,field,n);
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    narset.setCounters(forge.game.card.CounterEnumType.LOYALTY,6);
                    var cards=new ArrayList<Card>();
                    for(char k:hand.toCharArray())if(k!='-')cards.add(card(p,k));
                    p.getZone(ZoneType.Hand).setCards(cards);
                    var foe=enemy(q);
                    q.getZone(ZoneType.Battlefield).setCards(List.of(foe));
                    window(game,p,q,w,foe);
                    var sa=narset.getSpellAbilities().stream().filter(SpellAbility::isActivatedAbility).findFirst().get();
                    sa.setActivatingPlayer(p);
                    activators(p);
                    MyRandom.setRandom(new Random(seed));
                    boolean play=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
                    out.printf("N %s %s %d %d %d %d%n",mode,hand,n,w,seed,play?1:0);
                }
                // SaveCreature: Reincarnation with a removal spell on the stack.
                for(String mine:List.of("-","2","3","23","0","05"))
                for(int threat=0;threat<4;threat++)for(int victim=0;victim<2;victim++){
                    var game=game();
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    var own=new ArrayList<Card>();
                    for(char k:mine.toCharArray()){
                        if(k=='-')continue;
                        int s=k-'0';
                        var c=k=='0'?fixture(p,false,0,1,"Defender"):fixture(p,false,s,s,"");
                        c.setSickness(false);
                        own.add(c);
                    }
                    p.getZone(ZoneType.Battlefield).setCards(own);
                    var foe=enemy(q);
                    q.getZone(ZoneType.Battlefield).setCards(List.of(foe));
                    game.getPhaseHandler().devModeSet(PhaseType.MAIN1,q,false,6);
                    var reinc=make(p,List.of("Name:Reincarnation","ManaCost:1 G G","Types:Instant",
                        "A:SP$ DelayedTrigger | ValidTgts$ Creature | Mode$ ChangesZone | RememberObjects$ Targeted | ValidCard$ Card.IsTriggerRemembered | Origin$ Battlefield | Destination$ Graveyard | ThisTurn$ True | Execute$ TrigReturn | AILogic$ SaveCreature | SpellDescription$ Save.",
                        "SVar:TrigReturn:DB$ ChangeZone | ChangeType$ Creature.sharesOwnerWith TriggeredCard | Origin$ Graveyard | Destination$ Battlefield | Mandatory$ True | ChangeNum$ 1 | Hidden$ True"));
                    p.getZone(ZoneType.Hand).setCards(List.of(reinc));
                    // 1: destroy, 2: 3 damage, 3: 1 damage
                    if(threat>0&&victim<own.size()){
                        var src=fixture(q,false,0,0,"");
                        src.setType(CardType.parse("Instant",false));
                        String api=threat==1?"Destroy":threat==2?"DealDamage | NumDmg$ 3":"DealDamage | NumDmg$ 1";
                        var removal=forge.game.ability.AbilityFactory.getAbility("SP$ "+api+" | ValidTgts$ Creature | Cost$ 1 | SpellDescription$ Remove.",src);
                        removal.setActivatingPlayer(q);
                        removal.getTargets().add(own.get(victim));
                        game.getStack().add(removal);
                    }
                    var sa=first(reinc);
                    MyRandom.setRandom(new Random(7));
                    boolean play=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
                    var t=sa.getTargets().getFirstTargetedCard();
                    out.printf("R %s %s %d %d %d%n",mode,mine,threat,victim,play?own.indexOf(t):-1);
                }
                // Generic: the Execute of a delayed end-step trigger.
                for(char kind:"PQ".toCharArray())for(int w=0;w<3;w++)for(int life:new int[]{3,20})for(int seed=0;seed<4;seed++){
                    var game=game();
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    var h=card(p,kind);
                    p.getZone(ZoneType.Hand).setCards(List.of(h));
                    var field=new ArrayList<Card>();
                    lands(p,field,2);
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    q.setLife(life,null);
                    var foe=enemy(q);
                    q.getZone(ZoneType.Battlefield).setCards(List.of(foe));
                    window(game,p,q,w,foe);
                    var sa=first(h);
                    activators(p);
                    MyRandom.setRandom(new Random(seed));
                    boolean play=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
                    out.printf("G %s %c %d %d %d %d%n",mode,kind,w,life,seed,play?1:0);
                }
                // WeakerCreature: a reflexive destroy after a creature sacrifice.
                for(String mine:List.of("-","1","3","13","5"))for(String theirs:List.of("-","1","3","5","6","16"))for(int seed=0;seed<2;seed++){
                    var game=game();
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    var grist=make(p,List.of("Name:Grist","ManaCost:1 B G","Types:Legendary Planeswalker Grist","Loyalty:3",
                        "A:AB$ ImmediateTrigger | Cost$ SubCounter<2/LOYALTY> | Planeswalker$ True | Execute$ TrigDestroy | UnlessCost$ Sac<1/Creature> | UnlessPayer$ You | UnlessSwitched$ True | AILogic$ WeakerCreature | SpellDescription$ Sacrifice.",
                        "SVar:TrigDestroy:DB$ Destroy | ValidTgts$ Creature,Planeswalker | TgtPrompt$ Select target creature or planeswalker"));
                    var own=new ArrayList<Card>(List.of(grist));
                    for(char k:mine.toCharArray())if(k!='-'){var c=fixture(p,false,k-'0',k-'0',"");c.setSickness(false);own.add(c);}
                    p.getZone(ZoneType.Battlefield).setCards(own);
                    grist.setCounters(forge.game.card.CounterEnumType.LOYALTY,3);
                    var opp=new ArrayList<Card>();
                    for(char k:theirs.toCharArray())if(k!='-'){var c=fixture(q,false,k-'0',k-'0',"");c.setSickness(false);opp.add(c);}
                    q.getZone(ZoneType.Battlefield).setCards(opp);
                    game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,6);
                    var sa=grist.getSpellAbilities().stream().filter(SpellAbility::isActivatedAbility).findFirst().get();
                    sa.setActivatingPlayer(p);
                    activators(p);
                    MyRandom.setRandom(new Random(seed));
                    boolean play=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
                    out.printf("W %s %s %s %d %d%n",mode,mine,theirs,seed,play?1:0);
                }
                // A reflexive "when you do" after an optional sacrifice cost.
                for(String mine:List.of("-","1","3","13","5"))for(String theirs:List.of("-","1","3"))for(int life:new int[]{3,20}){
                    var game=game();
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    var host=make(p,List.of("Name:Manticore","ManaCost:2 R R","Types:Creature Manticore","PT:4/3",
                        "T:Mode$ ChangesZone | Origin$ Any | Destination$ Battlefield | ValidCard$ Card.Self | TriggerZones$ Battlefield | Execute$ DBTrigger | TriggerDescription$ Fling.",
                        "SVar:DBTrigger:AB$ ImmediateTrigger | Cost$ Sac<1/Creature.Other/another creature> | Execute$ TrigDamage | AILogic$ SacForDamage | TriggerDescription$ Damage.",
                        "SVar:TrigDamage:DB$ DealDamage | ValidTgts$ Any | NumDmg$ XPower",
                        "SVar:XPower:Spawner>Sacrificed$CardPower"));
                    var own=new ArrayList<Card>(List.of(host));
                    for(char k:mine.toCharArray())if(k!='-'){var c=fixture(p,false,k-'0',k-'0',"");c.setSickness(false);own.add(c);}
                    p.getZone(ZoneType.Battlefield).setCards(own);
                    var opp=new ArrayList<Card>();
                    for(char k:theirs.toCharArray())if(k!='-'){var c=fixture(q,false,k-'0',k-'0',"");c.setSickness(false);opp.add(c);}
                    q.getZone(ZoneType.Battlefield).setCards(opp);
                    q.setLife(life,null);
                    game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,6);
                    var trig=host.getTriggers().get(0);
                    var sa=trig.ensureAbility().copy(p);
                    sa.setTrigger(trig);
                    sa.setActivatingPlayer(p);
                    MyRandom.setRandom(new Random(7));
                    boolean yes=((PlayerControllerAi)p.getController()).getAi().doTrigger(sa,false);
                    var sac=ComputerUtil.chooseSacrificeType(p,"Creature.Other",sa,null,false,1,null);
                    out.printf("I %s %s %s %d %d %d%n",mode,mine,theirs,life,yes?1:0,sac==null||sac.isEmpty()?-1:own.indexOf(sac.get(0)));
                }
            }
            // saEvaluator: AIPriorityModifier and EndOfTurnLeavePlay.
            profile="Default";
            var game=game();
            var p=game.getPlayers().get(0);
            game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,6);
            String keys="dhBSKLX";
            var hand=new CardCollection();
            for(char k:keys.toCharArray())hand.add(card(p,k));
            p.getZone(ZoneType.Hand).setCards(hand);
            var ball=card(p,'L');
            var brand=card(p,'F');
            var field=new ArrayList<Card>(List.of(ball,brand));
            p.getZone(ZoneType.Battlefield).setCards(field);
            var all=new ArrayList<SpellAbility>();
            for(Card c:hand)all.add(first(c));
            for(Card c:field){
                for(var sa:c.getSpellAbilities())if(sa.isActivatedAbility()){sa.setActivatingPlayer(p);all.add(sa);}
            }
            if(all.size()!=9)throw new AssertionError(all);
            var ids=new ArrayList<Integer>();
            for(int i=0;i<all.size();i++)ids.add(i);
            var random=new Random(77);
            for(int j=0;j<96;j++){
                Collections.shuffle(ids,random);
                var offered=ids.subList(0,2+j%8);
                var spells=new ArrayList<SpellAbility>();
                for(int i:offered)spells.add(all.get(i));
                spells.sort(ComputerUtilAbility.saEvaluator);
                ComputerUtilAbility.sortCreatureSpells(spells);
                out.print("O");
                for(int i:offered)out.print(" "+i);
                out.print(" =");
                for(var sa:spells)out.print(" "+all.indexOf(sa));
                out.println();
            }
        }
    }
}
