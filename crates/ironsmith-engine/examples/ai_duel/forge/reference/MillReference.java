// SPDX-License-Identifier: GPL-3.0-or-later
// Probe MillAi through Forge's own handler on synthetic boards: targeted,
// X, self, each-player, creature tap and planeswalker mills, then the
// targetAI choice of a triggered mill.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.card.CounterEnumType;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.spellability.SpellAbility;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class MillReference extends ControlReference {
    static final String[][] CARDS = {
        {"Name:Glimpse the Unthinkable","ManaCost:U B","Types:Sorcery",
         "A:SP$ Mill | NumCards$ 10 | ValidTgts$ Player | SpellDescription$ Target player mills ten cards.",
         "Oracle:Target player mills ten cards."},
        {"Name:Doorkeeper","ManaCost:1 U","Types:Creature Homunculus","PT:0/4","K:Defender",
         "A:AB$ Mill | Cost$ 2 U T | NumCards$ X | ValidTgts$ Player | SpellDescription$ Target player mills X cards, where X is the number of creatures with defender you control.",
         "SVar:X:Count$Valid Creature.withDefender+YouCtrl",
         "Oracle:Defender\\n{2}{U}, {T}: Target player mills X cards, where X is the number of creatures with defender you control."},
        {"Name:Psychic Drain","ManaCost:X U B","Types:Sorcery",
         "A:SP$ Mill | ValidTgts$ Player | NumCards$ X | SubAbility$ DBYouGainLife | SpellDescription$ Target player mills X cards and you gain X life.",
         "SVar:DBYouGainLife:DB$ GainLife | Defined$ You | LifeAmount$ X",
         "SVar:X:Count$xPaid",
         "Oracle:Target player mills X cards and you gain X life."},
        {"Name:Liliana, the Last Hope","ManaCost:1 B B","Types:Legendary Planeswalker Liliana","Loyalty:3",
         "A:AB$ Pump | Cost$ AddCounter<1/LOYALTY> | Planeswalker$ True | NumAtt$ -2 | NumDef$ -1 | IsCurse$ True | Duration$ UntilYourNextTurn | TargetMin$ 0 | TargetMax$ 1 | ValidTgts$ Creature | SpellDescription$ Up to one target creature gets -2/-1 until your next turn.",
         "A:AB$ Mill | Cost$ SubCounter<2/LOYALTY> | NumCards$ 2 | AILogic$ LilianaMill | Planeswalker$ True | Defined$ You | SubAbility$ DBChangeZone | SpellDescription$ Mill two cards, then you may return a creature card from your graveyard to your hand.",
         "SVar:DBChangeZone:DB$ ChangeZone | Origin$ Graveyard | Destination$ Hand | ChangeType$ Creature.YouOwn | Hidden$ True",
         "SVar:PlayMain1:TRUE",
         "Oracle:[+1]: Up to one target creature gets -2/-1 until your next turn.\\n[-2]: Mill two cards, then you may return a creature card from your graveyard to your hand."},
        {"Name:Ghoulcaller's Bell","ManaCost:1","Types:Artifact",
         "A:AB$ Mill | Cost$ T | NumCards$ 1 | Defined$ Player | SpellDescription$ Each player mills a card.",
         "Oracle:{T}: Each player mills a card."},
        {"Name:Reflection","ManaCost:1 U","Types:Instant",
         "A:SP$ Mill | NumCards$ 3 | Defined$ You | SpellDescription$ Mill three cards.",
         "Oracle:Mill three cards."},
        {"Name:Flood of Memories","ManaCost:X U","Types:Sorcery",
         "A:SP$ Mill | Defined$ Player | NumCards$ X | SpellDescription$ Each player mills X cards.",
         "SVar:X:Count$xPaid",
         "Oracle:Each player mills X cards."},
        // Two mill abilities: the -X ability is the one evaluated.
        {"Name:Jace, the Perfected Mind","ManaCost:2 U U","Types:Legendary Planeswalker Jace","Loyalty:5",
         "A:AB$ Pump | Cost$ AddCounter<1/LOYALTY> | Planeswalker$ True | NumAtt$ -3 | IsCurse$ True | Duration$ UntilYourNextTurn | TargetMin$ 0 | TargetMax$ 1 | ValidTgts$ Creature | TgtPrompt$ Select up to one target creature | SpellDescription$ Until your next turn, up to one target creature gets -3/-0.",
         "A:AB$ Mill | Cost$ SubCounter<2/LOYALTY> | NumCards$ 3 | Planeswalker$ True | ValidTgts$ Player | SubAbility$ DBDraw | SpellDescription$ Target player mills three cards.",
         "SVar:DBDraw:DB$ Draw | NumCards$ Y | SpellDescription$ Then if a graveyard has twenty or more cards in it, you draw three cards. Otherwise, you draw a card.",
         "A:AB$ Mill | Cost$ SubCounter<X/LOYALTY> | NumCards$ Z | Planeswalker$ True | Ultimate$ True | ValidTgts$ Player | SpellDescription$ Target player mills three times X cards.",
         "SVar:Y:Count$Compare CheckGrave GE20.3.1",
         "SVar:CheckGrave:PlayerCountPlayers$HighestValidGraveyard Card.YouOwn",
         "SVar:X:Count$xPaid",
         "SVar:Z:SVar$X/Times.3",
         "Oracle:[+1]: Until your next turn, up to one target creature gets -3/-0.\\n[-2]: Target player mills three cards. Then if a graveyard has twenty or more cards in it, you draw three cards. Otherwise, you draw a card.\\n[-X]: Target player mills three times X cards."},
        // castSpellInMain1 with a PumpAll subability. The creature column
        // puts a creature on our battlefield instead of our graveyard.
        {"Name:Tidal Rally","ManaCost:1 U","Types:Sorcery",
         "A:SP$ Mill | NumCards$ 2 | ValidTgts$ Player | SubAbility$ DBPumpAll | SpellDescription$ Target player mills two cards.",
         "SVar:DBPumpAll:DB$ PumpAll | ValidCards$ Creature.YouCtrl | NumAtt$ +1 | SpellDescription$ Creatures you control get +1/+0 until end of turn.",
         "Oracle:Target player mills two cards. Creatures you control get +1/+0 until end of turn."},
    };
    static final String[] TRIGGER = {"Name:Millwatch","ManaCost:2","Types:Artifact",
        "T:Mode$ Phase | Phase$ Upkeep | ValidPlayer$ You | TriggerZones$ Battlefield | Execute$ TrigMill | TriggerDescription$ At the beginning of your upkeep, target player mills three cards.",
        "SVar:TrigMill:DB$ Mill | NumCards$ 3 | ValidTgts$ Player",
        "Oracle:At the beginning of your upkeep, target player mills three cards."};

    static boolean permanent(int card){return card==1||card==3||card==4||card==7;}
    static boolean instant(int card){return card==1||card==4||card==5;}
    static final int[] LIBRARIES={3,8,10,40};

    static Card make(Player owner,String... script){
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of(script)),"TST",CardRarity.Common),owner);
    }

    static Game game(String name){
        var entries=List.of(registered("A"),registered("B"));
        var rules=new GameRules(GameType.Constructed);
        return new Game(entries,rules,new Match(rules,entries,name));
    }

    // Window 0: our main 1. 1: our main 2. 2: the opponent's end step.
    static String cast(int card,int window,int mine,int theirs,int creature,int seed){
        var game=game("Mill");
        var p=game.getPlayers().get(0);
        var q=game.getPlayers().get(1);
        var ph=game.getPhaseHandler();
        ph.devModeSet(new PhaseType[]{PhaseType.MAIN1,PhaseType.MAIN2,PhaseType.END_OF_TURN}[window],window==2?q:p,false,5);
        p.getZone(ZoneType.Library).setCards(SpellReference.cards(p,mine));
        q.getZone(ZoneType.Library).setCards(SpellReference.cards(q,theirs));
        p.getZone(ZoneType.Graveyard).setCards(creature==1&&card!=8?SpellReference.cards(p,1):List.of());
        var field=new ArrayList<Card>();
        for(int i=0;i<6;i++)field.add(LandReference.land(p,1));
        for(int i=0;i<6;i++)field.add(LandReference.land(p,2));
        if(creature==1&&card==8)field.addAll(SpellReference.cards(p,1));
        var host=make(p,CARDS[card]);
        if(permanent(card))field.add(host);
        else p.getZone(ZoneType.Hand).setCards(List.of(host));
        p.getZone(ZoneType.Battlefield).setCards(field);
        host.setSickness(false);
        if(card==3)host.setCounters(CounterEnumType.LOYALTY,3);
        if(card==7)host.setCounters(CounterEnumType.LOYALTY,5);
        game.getAction().checkStaticAbilities();
        SpellAbility sa=card==7
            ?host.getSpellAbilities().stream().filter(a->a.getApi()==forge.game.ability.ApiType.Mill).reduce((a,b)->b).get()
            :card==3
            ?host.getSpellAbilities().stream().filter(a->a.getApi()==forge.game.ability.ApiType.Mill).findFirst().get()
            :permanent(card)?host.getSpellAbilities().stream().filter(SpellAbility::isActivatedAbility).findFirst().get()
            :host.getFirstSpellAbility();
        sa.setActivatingPlayer(p);
        MyRandom.setRandom(new Random(seed));
        var result=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
        var who=sa.getTargets().getFirstTargetedPlayer();
        int target=!result.willingToPlay()||who==null?-1:who==p?0:1;
        boolean x=card==2||card==6||card==7;
        Integer paid=sa.getXManaCostPaid();
        return (result.willingToPlay()?"cast":"no")+" "+target+" "+(x&&result.willingToPlay()&&paid!=null?paid:-1);
    }

    // doTrigger for a targeted upkeep mill.
    static String trigger(int mine,int theirs,boolean mandatory){
        var game=game("Trigger");
        var p=game.getPlayers().get(0);
        var q=game.getPlayers().get(1);
        game.getPhaseHandler().devModeSet(PhaseType.UPKEEP,p,false,5);
        p.getZone(ZoneType.Library).setCards(SpellReference.cards(p,mine));
        q.getZone(ZoneType.Library).setCards(SpellReference.cards(q,theirs));
        var host=make(p,TRIGGER);
        p.getZone(ZoneType.Battlefield).setCards(List.of(host));
        game.getAction().checkStaticAbilities();
        var sa=host.getTriggers().get(0).ensureAbility();
        sa.setActivatingPlayer(p);
        MyRandom.setRandom(new Random(0));
        boolean yes=SpellApiToAi.Converter.get(sa).doTrigger(p,sa,mandatory);
        var who=sa.getTargets().getFirstTargetedPlayer();
        return (yes?"yes":"no")+" "+(who==null?-1:who==p?0:1);
    }

    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        for(String type:LandReference.names) CardType.Constant.BASIC_TYPES.add(type);
        CardType.Constant.CREATURE_TYPES.addAll(List.of("Homunculus"));
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        try(var out=new PrintWriter(args[1])){
            for(String mode:List.of("Default","Cautious","Experimental","Reckless")){
                profile=mode;
                for(int seed=0;seed<4;seed++)
                for(int card=0;card<CARDS.length;card++)
                for(int window=0;window<3;window++){
                    if(window==2&&!instant(card))continue;
                    for(int mine:LIBRARIES)for(int theirs:LIBRARIES)for(int creature=0;creature<2;creature++)
                        out.printf("cast %s %d %d %d %d %d %d %s%n",mode,seed,card,window,mine,theirs,creature,
                            cast(card,window,mine,theirs,creature,seed));
                }
            }
            profile="Default";
            for(int mine:new int[]{0,3,40})for(int theirs:new int[]{0,2,3,40})for(int mandatory=0;mandatory<2;mandatory++)
                out.printf("trigger %d %d %d %s%n",mine,theirs,mandatory,trigger(mine,theirs,mandatory==1));
        }
    }
}
