// SPDX-License-Identifier: GPL-3.0-or-later
// CopyPermanentAi, targeted CloneAi and RepeatAi CopyBestCreature on
// synthetic boards with creatures of different value, a legend, a
// creature named like the Different host, artifacts and tokens.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.ability.AbilityFactory;
import forge.game.card.Card;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.spellability.SpellAbility;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class CopyPermReference extends ControlReference {
    static Card script(Player owner,String... lines){
        var all=new ArrayList<>(List.of(lines));
        all.add("Oracle:Test.");
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(all),"TST",CardRarity.Common),owner);
    }

    // Board codes: digits are ThreatN creatures, G a legendary 4/4,
    // R a 6/6 named Reflection, B and A artifacts, T a 2/2 creature token.
    static List<Card> board(Player owner,String group){
        var cards=new ArrayList<Card>();
        for(char k:group.toCharArray()){
            switch(k){
                case '-'->{}
                case 'G'->cards.add(script(owner,"Name:Legend","ManaCost:4","Types:Legendary Creature","PT:4/4"));
                case 'R'->cards.add(script(owner,"Name:Reflection","ManaCost:4","Types:Creature","PT:6/6"));
                case 'T'->{
                    var token=CurveReference.card(owner,2);
                    token.setGamePieceType(GamePieceType.TOKEN);
                    cards.add(token);
                }
                default->cards.add(field(owner,String.valueOf(k)).get(0));
            }
        }
        return cards;
    }

    static final String[] ABILITIES={
        // 0 Rite of Replication
        "SP$ CopyPermanent | Cost$ 1 | ValidTgts$ Creature | SpellDescription$ Copy.",
        // 1 Kiki-Jiki, Mirror Breaker
        "AB$ CopyPermanent | Cost$ 1 | ValidTgts$ Creature.nonLegendary+YouCtrl | AddKeywords$ Haste | AtEOT$ Sacrifice | SpellDescription$ Copy.",
        // 2 Saheeli Rai
        "AB$ CopyPermanent | Cost$ 1 | ValidTgts$ Creature.YouCtrl,Artifact.YouCtrl | AddTypes$ Artifact | PumpKeywords$ Haste | AtEOT$ Exile | SpellDescription$ Copy.",
        // 3 Reflection of Kiki-Jiki
        "AB$ CopyPermanent | Cost$ 1 | ValidTgts$ Creature.YouCtrl+nonLegendary+Other | AddKeywords$ Haste | AtEOT$ Sacrifice | AILogic$ Different | SpellDescription$ Copy.",
        // 4 a nonlegendary copy of a creature we control
        "AB$ CopyPermanent | Cost$ 1 | ValidTgts$ Creature.YouCtrl | NonLegendary$ True | SpellDescription$ Copy.",
        // 5 Cytoshape
        "SP$ Clone | Cost$ 1 | Choices$ Creature.nonLegendary | ValidTgts$ Creature | Duration$ UntilEndOfTurn | SpellDescription$ Copy.",
        // 6 Shapesharer
        "AB$ Pump | Cost$ 1 | ValidTgts$ Creature.Shapeshifter | AILogic$ Pump | SubAbility$ ShapesharerCopy | SpellDescription$ Copy.",
    };

    static Card host(Player p,int k){
        String ability="A:"+ABILITIES[k];
        return switch(k){
            case 0,5->script(p,"Name:Spell","ManaCost:1","Types:Instant",ability);
            case 3->script(p,"Name:Reflection","ManaCost:3","Types:Creature","PT:2/2",ability);
            case 6->script(p,"Name:Engine","ManaCost:2","Types:Enchantment",ability,
                "SVar:ShapesharerCopy:DB$ Clone | ValidTgts$ Creature | CloneTarget$ ParentTarget | Duration$ UntilYourNextTurn");
            default->script(p,"Name:Engine","ManaCost:2","Types:Enchantment",ability);
        };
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
        PhaseType[] WINDOWS={PhaseType.MAIN1,PhaseType.COMBAT_DECLARE_ATTACKERS,PhaseType.MAIN2,PhaseType.END_OF_TURN};
        var mines=List.of("-","1","13","G","G2","5G","BA","R1","2A");
        var theirs=List.of("-","4","G5");
        try(var out=new PrintWriter(args[1])){
            for(String mode:List.of("Default","Cautious","Reckless","Experimental"))
            for(int seed=0;seed<4;seed++){
                profile=mode;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"CopyPerm"));
                game.setAge(GameStage.Play);
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                var ph=game.getPhaseHandler();
                // P: priority decisions and the chosen target.
                for(int k=0;k<ABILITIES.length;k++)
                for(String mine:mines)for(String other:theirs){
                    var source=host(p,k);
                    var own=board(p,mine);
                    var opp=board(q,other);
                    var all=new ArrayList<Card>(own);
                    all.addAll(opp);
                    var field=new ArrayList<Card>(own);
                    if(k==0||k==5)p.getZone(ZoneType.Hand).setCards(List.of(source));
                    else{
                        p.getZone(ZoneType.Hand).setCards(List.of());
                        field.add(source);
                    }
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    q.getZone(ZoneType.Battlefield).setCards(opp);
                    var sa=k==0||k==5?source.getFirstSpellAbility()
                        :source.getSpellAbilities().stream().filter(a->a.isActivatedAbility()).findFirst().get();
                    sa.setActivatingPlayer(p);
                    for(int w=0;w<WINDOWS.length;w++){
                        ph.devModeSet(WINDOWS[w],w==3?q:p,false,7);
                        sa.resetTargets();
                        MyRandom.setRandom(new Random(seed));
                        var answer=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                        int target=answer.willingToPlay()?all.indexOf(sa.getTargetCard()):-1;
                        out.printf("P %s %d %d %s %s %d %s %d%n",mode,seed,k,mine,other,w,
                            answer.willingToPlay()?"cast":answer.decision().name(),target);
                    }
                }
                p.getZone(ZoneType.Hand).setCards(List.of());
                ph.devModeSet(PhaseType.UPKEEP,p,false,7);
                for(String mine:mines)for(String other:theirs){
                    var own=board(p,mine);
                    var opp=board(q,other);
                    var all=new ArrayList<Card>(own);
                    all.addAll(opp);
                    // T: Cryptoplasm's CloneBestCreature trigger and its confirmation.
                    var morph=script(p,"Name:Morph","ManaCost:3","Types:Creature","PT:2/2");
                    var field=new ArrayList<Card>(own);
                    field.add(morph);
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    q.getZone(ZoneType.Battlefield).setCards(opp);
                    var clone=AbilityFactory.getAbility("DB$ Clone | ValidTgts$ Creature.Other | Optional$ True | AILogic$ CloneBestCreature | SpellDescription$ Copy.",morph);
                    clone.setActivatingPlayer(p);
                    MyRandom.setRandom(new Random(seed));
                    var ai=SpellApiToAi.Converter.get(clone);
                    boolean will=ai.doTriggerNoCostWithSubs(p,clone,false).willingToPlay();
                    int target=all.indexOf(clone.getTargetCard());
                    boolean confirm=ai.confirmAction(p,clone,null,"",Map.of());
                    out.printf("T %s %d %s %s %d %d %d%n",mode,seed,mine,other,will?1:0,target,confirm?1:0);
                    // D: Delina's CopyBestCreature.IgnoreLegendary target.
                    var delina=script(p,"Name:Delina","ManaCost:3 R","Types:Legendary Creature Elf Shaman","PT:3/2",
                        "SVar:DBLoop:DB$ Repeat | ValidTgts$ Creature.YouCtrl | RepeatSubAbility$ DBCopy | AILogic$ CopyBestCreature.IgnoreLegendary",
                        "SVar:DBCopy:DB$ CopyPermanent | Defined$ Targeted | TokenTapped$ True | TokenAttacking$ True | NonLegendary$ True");
                    field=new ArrayList<Card>(own);
                    field.add(delina);
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    var loop=AbilityFactory.getAbility(delina.getSVar("DBLoop"),delina);
                    loop.setActivatingPlayer(p);
                    MyRandom.setRandom(new Random(seed));
                    will=SpellApiToAi.Converter.get(loop).doTriggerNoCostWithSubs(p,loop,false).willingToPlay();
                    var chosen=loop.getTargetCard();
                    out.printf("D %s %d %s %s %d %d%n",mode,seed,mine,other,will?1:0,chosen==delina?99:all.indexOf(chosen));
                    // M: Phantasmal Image entering as a copy.
                    p.getZone(ZoneType.Battlefield).setCards(own);
                    var image=script(p,"Name:Image","ManaCost:1 U","Types:Creature Illusion","PT:0/0",
                        "SVar:DBCopy:DB$ Clone | Choices$ Creature.Other | AddTypes$ Illusion");
                    p.getZone(ZoneType.Hand).setCards(List.of(image));
                    var copy=AbilityFactory.getAbility(image.getSVar("DBCopy"),image);
                    copy.setActivatingPlayer(p);
                    MyRandom.setRandom(new Random(seed));
                    ai=SpellApiToAi.Converter.get(copy);
                    will=ai.doTriggerNoCostWithSubs(p,copy,false).willingToPlay();
                    var options=new ArrayList<Card>();
                    for(var c:all)if(c.isCreature())options.add(c);
                    var pick=options.isEmpty()?null:ai.chooseSingleEntity(p,copy,options,true,p,Map.of());
                    out.printf("M %s %d %s %s %d %d%n",mode,seed,mine,other,will?1:0,all.indexOf(pick));
                    p.getZone(ZoneType.Hand).setCards(List.of());
                }
                // S: Second Harvest's DuplicatePerms with 0-3 tokens.
                for(String mine:List.of("-","T","1","TT","T1","TTT","1TT"))
                for(int w=0;w<WINDOWS.length;w++){
                    var own=board(p,mine);
                    p.getZone(ZoneType.Battlefield).setCards(own);
                    q.getZone(ZoneType.Battlefield).setCards(List.of());
                    var harvest=script(p,"Name:Harvest","ManaCost:1","Types:Instant",
                        "A:SP$ CopyPermanent | Cost$ 1 | Defined$ Valid Permanent.token+YouCtrl | AILogic$ DuplicatePerms | SpellDescription$ Copy.");
                    p.getZone(ZoneType.Hand).setCards(List.of(harvest));
                    var sa=harvest.getFirstSpellAbility();
                    sa.setActivatingPlayer(p);
                    ph.devModeSet(WINDOWS[w],w==3?q:p,false,7);
                    MyRandom.setRandom(new Random(seed));
                    var answer=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                    out.printf("S %s %d %s %d %s%n",mode,seed,mine,w,answer.willingToPlay()?"cast":answer.decision().name());
                }
            }
        }
    }
}
