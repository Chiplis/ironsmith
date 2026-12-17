// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.ability.AbilityFactory;
import forge.game.card.Card;
import forge.game.combat.Combat;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

// PumpAllAi on mass pumps and curses. Our creatures (1 to 4) and the
// opponent's (none to four) meet in five windows: our first main phase,
// our declare blockers step (our creatures attack, the opponent's block
// them in order), the opponent's declare attackers step (all of theirs
// attack, our first creature is tapped), the opponent's declare blockers
// step (ours block theirs in order) and our second main phase. A second
// variant has the opponent's 2-damage sweeper on the stack. Each row
// records the play decision, the targeted player (1 us, 2 them) and the
// decision for the same ability as an optional trigger. The haste spells
// run in main phases only, with our creatures summoning sick.
public class PumpAllReference extends ControlReference {
    static final String[] SPELLS={
        // Overrun
        "Sorcery|SP$ PumpAll | ValidCards$ Creature.YouCtrl | NumAtt$ +3 | NumDef$ +3 | KW$ Trample",
        // Holy Light
        "Instant|SP$ PumpAll | ValidCards$ Creature.nonWhite | IsCurse$ True | NumAtt$ -1 | NumDef$ -1",
        // Infest
        "Sorcery|SP$ PumpAll | ValidCards$ Creature | NumAtt$ -2 | NumDef$ -2 | IsCurse$ True",
        // Rallying Roar
        "Instant|SP$ PumpAll | ValidCards$ Creature.YouCtrl | NumAtt$ +1 | NumDef$ +1 | AILogic$ UntapCombatTrick | SubAbility$ DBUntapAll\nSVar:DBUntapAll:DB$ UntapAll | ValidCards$ Creature.YouCtrl",
        // Creatures target player controls get -2/-0.
        "Instant|SP$ PumpAll | ValidTgts$ Player | ValidCards$ Creature | NumAtt$ -2 | IsCurse$ True",
        // Turn the Tide
        "Instant|SP$ PumpAll | ValidCards$ Creature.OppCtrl | IsCurse$ True | NumAtt$ -2",
        // Creatures target player controls get +1/+1.
        "Instant|SP$ PumpAll | ValidTgts$ Player | ValidCards$ Creature | NumAtt$ +1 | NumDef$ +1",
        // Creatures you control get +1/+0 and gain haste (sorcery and
        // instant). Our creatures are summoning sick.
        "Sorcery|SP$ PumpAll | ValidCards$ Creature.YouCtrl | NumAtt$ +1 | KW$ Haste",
        "Instant|SP$ PumpAll | ValidCards$ Creature.YouCtrl | NumAtt$ +1 | KW$ Haste",
        // A mass pump followed by an unrelated untap: not UntapCombatTrick.
        "Instant|SP$ PumpAll | ValidCards$ Creature.YouCtrl | NumAtt$ +1 | NumDef$ +1 | SubAbility$ DBUntapAll\nSVar:DBUntapAll:DB$ UntapAll | ValidCards$ Land.YouCtrl",
    };
    static final String[] OURS={"2","33","123","1122"};
    static final String[] THEIRS={"-","1","3","123","1111"};

    static Card tapper(Player owner,int power){
        var lines=List.of("Name:Probe","ManaCost:3","Types:Creature","PT:"+power+"/"+power,
            "A:AB$ GainLife | Cost$ T | LifeAmount$ 1 | SpellDescription$ You gain 1 life.","Oracle:{T}: You gain 1 life.");
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),owner);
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
        try(var out=new PrintWriter(args[1])){
            for(String mode:List.of("Default","Cautious","Experimental","Reckless")){
                profile=mode;
                for(int spell=0;spell<SPELLS.length;spell++)
                for(int ours=0;ours<OURS.length;ours++)
                for(int theirs=0;theirs<THEIRS.length;theirs++)
                for(int window=0;window<5;window++)
                for(int stack=0;stack<2;stack++){
                    var parts=SPELLS[spell].split("\\|",2);
                    boolean sorcery=parts[0].equals("Sorcery");
                    if(sorcery&&(stack==1||window%4!=0))continue;
                    // The haste spells run in main phases only.
                    boolean haste=spell==7||spell==8;
                    if(haste&&window%4!=0)continue;
                    for(int seed=0;seed<4;seed++){
                        var entries=List.of(registered("A"),registered("B"));
                        var rules=new GameRules(GameType.Constructed);
                        var game=new Game(entries,rules,new Match(rules,entries,"PumpAll"));
                        var p=game.getPlayers().get(0);
                        var q=game.getPlayers().get(1);
                        p.setLife(7,null);
                        var ph=game.getPhaseHandler();
                        boolean own=window==0||window==1||window==4;
                        var phase=switch(window){
                            case 0 -> PhaseType.MAIN1;
                            case 1,3 -> PhaseType.COMBAT_DECLARE_BLOCKERS;
                            case 2 -> PhaseType.COMBAT_DECLARE_ATTACKERS;
                            default -> PhaseType.MAIN2;
                        };
                        ph.devModeSet(phase,own?p:q,false,7);
                        var mine=new ArrayList<Card>();
                        for(int i=0;i<5;i++)mine.add(LandReference.land(p,4));
                        var us=new ArrayList<Card>();
                        for(char k:OURS[ours].toCharArray()){
                            // With the haste spells, our first creature has a
                            // tap ability on odd boards.
                            var c=haste&&us.isEmpty()&&ours%2==1?tapper(p,k-'0'):TrickReference.creature(p,k-'0',"");
                            c.setSickness(haste);
                            us.add(c);
                        }
                        mine.addAll(us);
                        var them=new ArrayList<Card>();
                        for(char k:THEIRS[theirs].toCharArray()){
                            if(k=='-')continue;
                            var c=TrickReference.creature(q,k-'0',"");
                            c.setSickness(false);
                            them.add(c);
                        }
                        p.getZone(ZoneType.Battlefield).setCards(mine);
                        q.getZone(ZoneType.Battlefield).setCards(them);
                        if(window>=1&&window<=3){
                            var combat=new Combat(own?p:q);
                            ph.setCombat(combat);
                            var attackers=own?us:them;
                            var blockers=own?them:us;
                            for(var a:attackers){
                                combat.addAttacker(a,own?q:p);
                                a.setTapped(true);
                            }
                            if(window==2)us.get(0).setTapped(true);
                            if(window!=2){
                                for(int i=0;i<attackers.size();i++){
                                    var a=attackers.get(i);
                                    if(i<blockers.size()){
                                        combat.addBlocker(a,blockers.get(i));
                                        combat.setBlocked(a,true);
                                    }else{
                                        combat.setBlocked(a,false);
                                    }
                                }
                            }
                        }
                        if(stack==1){
                            var sweeper=Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of("Name:Pyroclasm","ManaCost:1 R","Types:Sorcery",
                                "A:SP$ DamageAll | ValidCards$ Creature | NumDmg$ 2 | SpellDescription$ Probe.","Oracle:Probe.")),"TST",CardRarity.Common),q);
                            var burn=sweeper.getFirstSpellAbility();
                            burn.setActivatingPlayer(q);
                            game.getStack().add(burn);
                        }
                        var lines=parts[1].split("\n");
                        var script=new ArrayList<>(List.of("Name:Probe Spell","ManaCost:G","Types:"+parts[0],
                            "A:"+lines[0]+" | SpellDescription$ Probe.","Oracle:Probe."));
                        script.addAll(Arrays.asList(lines).subList(1,lines.length));
                        var host=Card.fromPaperCard(new PaperCard(CardRules.fromScript(script),"TST",CardRarity.Common),p);
                        p.getZone(ZoneType.Hand).setCards(List.of(host));
                        var sa=host.getFirstSpellAbility();
                        sa.setActivatingPlayer(p);
                        MyRandom.setRandom(new Random(seed));
                        var decision=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                        int target=0;
                        if(decision.willingToPlay()&&sa.usesTargeting()){
                            var who=sa.getTargets().getFirstTargetedPlayer();
                            target=who==p?1:who==q?2:-1;
                        }
                        // doTriggerNoCost as an optional trigger, from the same seed.
                        sa.resetTargets();
                        MyRandom.setRandom(new Random(seed));
                        boolean trigger=SpellApiToAi.Converter.get(sa).doTrigger(p,sa,false);
                        out.printf("%s %d %d %d %d %d %d %d %d %d%n",mode,spell,ours,theirs,window,stack,seed,decision.willingToPlay()?1:0,target,trigger?1:0);
                    }
                }
            }
        }
    }
}
