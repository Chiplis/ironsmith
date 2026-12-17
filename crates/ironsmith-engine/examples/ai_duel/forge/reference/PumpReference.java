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

// PumpAi on targeted pumps and curses: one friendly 2/2 against several
// opposing boards in seven windows of a turn cycle. Each row records the
// play decision and the index of the chosen target.
public class PumpReference extends ControlReference {
    static final String[] SPELLS={
        "SP$ Pump | ValidTgts$ Creature | NumAtt$ +3 | NumDef$ +3",
        "SP$ Pump | ValidTgts$ Creature | KW$ Flying",
        "SP$ Pump | ValidTgts$ Creature.YouCtrl | NumAtt$ +1 | NumDef$ +1 | KW$ Hexproof",
        "SP$ Pump | ValidTgts$ Creature | KW$ HIDDEN CARDNAME can't attack or block. | IsCurse$ True",
        "SP$ Pump | ValidTgts$ Creature | KW$ HIDDEN CARDNAME can't block. | IsCurse$ True",
        "SP$ Pump | ValidTgts$ Creature | NumAtt$ -2 | NumDef$ -2 | IsCurse$ True",
        "SP$ Pump | ValidTgts$ Creature | NumAtt$ +X | NumDef$ +X",
        "AB$ Pump | Cost$ 3 T | ValidTgts$ Creature | NumAtt$ +2 | Duration$ UntilUntaps | AILogic$ ContinuousBonus",
        "SP$ Pump | ValidTgts$ Creature.OppCtrl | KW$ HIDDEN CARDNAME can't attack or block. & HIDDEN CARDNAME's activated abilities can't be activated. | IsCurse$ True | Duration$ UntilYourNextTurn",
        "SP$ Pump | ValidTgts$ Creature | SubAbility$ DBGainLife\nSVar:DBGainLife:DB$ GainLife | Defined$ You | LifeAmount$ X\nSVar:X:Targeted$CardPower",
    };
    // Opposing boards: power and keyword of each creature.
    static final String[][] BOARDS={{},{"2"},{"2Flying"},{"2Reach"},{"3","1Flying"}};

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
                for(int board=0;board<BOARDS.length;board++)
                for(int window=0;window<7;window++)
                for(int seed=0;seed<4;seed++){
                    var entries=List.of(registered("A"),registered("B"));
                    var rules=new GameRules(GameType.Constructed);
                    var game=new Game(entries,rules,new Match(rules,entries,"Pump"));
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    var ph=game.getPhaseHandler();
                    boolean own=window<3||window==5;
                    var phase=switch(window){
                        case 0 -> PhaseType.MAIN1;
                        case 1,3 -> PhaseType.COMBAT_DECLARE_ATTACKERS;
                        case 2,4 -> PhaseType.COMBAT_DECLARE_BLOCKERS;
                        case 5 -> PhaseType.MAIN2;
                        default -> PhaseType.END_OF_TURN;
                    };
                    ph.devModeSet(phase,own?p:q,false,7);
                    var unit=TrickReference.creature(p,2,"");
                    unit.setSickness(false);
                    var mine=new ArrayList<Card>();
                    for(int i=0;i<4;i++)mine.add(LandReference.land(p,4));
                    mine.add(unit);
                    var all=new ArrayList<Card>();
                    all.add(unit);
                    var theirs=new ArrayList<Card>();
                    for(String b:BOARDS[board]){
                        var c=TrickReference.creature(q,b.charAt(0)-'0',b.substring(1));
                        c.setSickness(false);
                        theirs.add(c);
                    }
                    all.addAll(theirs);
                    q.getZone(ZoneType.Battlefield).setCards(theirs);
                    var parts=SPELLS[spell].split("\n");
                    var text="A:"+parts[0]+" | SpellDescription$ Probe.";
                    var extra=Arrays.asList(parts).subList(1,parts.length);
                    Card host;
                    if(spell==7){
                        host=Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of("Name:Sword","ManaCost:3","Types:Artifact",
                            text,"Oracle:Probe.")),"TST",CardRarity.Common),p);
                        mine.add(host);
                        all.add(host);
                        p.getZone(ZoneType.Hand).setCards(List.of());
                    }else{
                        var script=new ArrayList<>(List.of("Name:Probe Spell",
                            spell==6?"ManaCost:X G":"ManaCost:G","Types:Instant",text,"SVar:X:Count$xPaid","Oracle:Probe."));
                        script.addAll(extra);
                        host=Card.fromPaperCard(new PaperCard(CardRules.fromScript(script),"TST",CardRarity.Common),p);
                        p.getZone(ZoneType.Hand).setCards(List.of(host));
                    }
                    p.getZone(ZoneType.Battlefield).setCards(mine);
                    if(window>=1&&window<=4){
                        var combat=new Combat(own?p:q);
                        ph.setCombat(combat);
                        if(own){
                            combat.addAttacker(unit,q);
                            if(window==2&&!theirs.isEmpty()){
                                combat.addBlocker(unit,theirs.get(0));
                                combat.setBlocked(unit,true);
                            }
                        }else if(!theirs.isEmpty()){
                            var attacker=theirs.get(0);
                            combat.addAttacker(attacker,p);
                            if(window==4){
                                combat.addBlocker(attacker,unit);
                                combat.setBlocked(attacker,true);
                            }
                        }
                    }
                    var sa=host.getSpellAbilities().stream().filter(a->a.getApi()==forge.game.ability.ApiType.Pump).findFirst().get();
                    sa.setActivatingPlayer(p);
                    MyRandom.setRandom(new Random(seed));
                    var decision=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                    int target=decision.willingToPlay()?all.indexOf(sa.getTargetCard()):-1;
                    out.printf("%s %d %d %d %d %d %d%n",mode,spell,board,window,seed,decision.willingToPlay()?1:0,target);
                }
            }
        }
    }
}
