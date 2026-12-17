// SPDX-License-Identifier: GPL-3.0-or-later
// Probe DrawAi, the Necropotence and Yawgmoth's Bargain strategies with a
// Black Vise in play, Laboratory Maniac and the draw-count number choices.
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

public class DrawReference extends ControlReference {
    static final String[][] SPELLS = {
        {"Name:Sign in Blood","ManaCost:B B","Types:Sorcery",
         "A:SP$ Draw | NumCards$ 2 | ValidTgts$ Player | SubAbility$ DBLoseLife | SpellDescription$ Target player draws two cards and loses 2 life.",
         "SVar:DBLoseLife:DB$ LoseLife | LifeAmount$ 2 | Defined$ Targeted",
         "Oracle:Target player draws two cards and loses 2 life."},
        {"Name:Night's Whisper","ManaCost:1 B","Types:Sorcery",
         "A:SP$ Draw | NumCards$ 2 | SubAbility$ DBLoseLife | SpellDescription$ You draw two cards and you lose 2 life.",
         "SVar:DBLoseLife:DB$ LoseLife | LifeAmount$ 2",
         "Oracle:You draw two cards and you lose 2 life."},
        {"Name:Words of Wisdom","ManaCost:1 U","Types:Instant",
         "A:SP$ Draw | NumCards$ 2 | SubAbility$ DBDraw | SpellDescription$ You draw two cards, then each other player draws a card.",
         "SVar:DBDraw:DB$ Draw | Defined$ Player.Other | NumCards$ 1",
         "Oracle:You draw two cards, then each other player draws a card."},
        {"Name:Stroke of Genius","ManaCost:X 2 U","Types:Instant",
         "A:SP$ Draw | ValidTgts$ Player | NumCards$ X | SpellDescription$ Target player draws X cards.",
         "SVar:X:Count$xPaid",
         "Oracle:Target player draws X cards."},
    };
    static final String[] MANIAC = {"Name:Laboratory Maniac","ManaCost:2 U","Types:Creature Human Wizard","PT:2/2",
        "R:Event$ Draw | ActiveZones$ Battlefield | ValidPlayer$ You | IsPresent$ Card.YouOwn | PresentZone$ Library | PresentCompare$ EQ0 | ReplaceWith$ Win | Description$ If you would draw a card while your library has no cards in it, you win the game instead.",
        "SVar:Win:DB$ WinsGame | Defined$ You",
        "Oracle:If you would draw a card while your library has no cards in it, you win the game instead."};
    static final String[] VISE = {"Name:Black Vise","ManaCost:1","Types:Artifact",
        "T:Mode$ Phase | Phase$ Upkeep | ValidPlayer$ Player.Chosen | TriggerZones$ Battlefield | Execute$ TrigDamage | TriggerDescription$ At the beginning of the chosen player's upkeep, CARDNAME deals X damage to that player, where X is the number of cards in their hand minus 4.",
        "SVar:TrigDamage:DB$ DealDamage | Defined$ ChosenPlayer | NumDmg$ X",
        "SVar:X:Count$ValidHand Card.ChosenCtrl/Minus.4",
        "Oracle:At the beginning of the chosen player's upkeep, CARDNAME deals X damage to that player, where X is the number of cards in their hand minus 4."};
    static final String[] BARGAIN = {"Name:Yawgmoth's Bargain","ManaCost:4 B B","Types:Enchantment",
        "A:AB$ Draw | Cost$ PayLife<1> | NumCards$ 1 | AILogic$ YawgmothsBargain | AILifeThreshold$ 1 | SpellDescription$ Draw a card.",
        "Oracle:Pay 1 life: Draw a card."};
    static final String[] NECRO = {"Name:Necropotence","ManaCost:B B B","Types:Enchantment",
        "Oracle:Pay 1 life: Exile the top card of your library face down."};

    static Card make(Player owner,String... script){
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of(script)),"TST",CardRarity.Common),owner);
    }

    static List<Card> lands(Player p){
        var field=new ArrayList<Card>();
        for(int i=0;i<4;i++)field.add(LandReference.land(p,1));
        for(int i=0;i<3;i++)field.add(LandReference.land(p,2));
        return field;
    }

    // One fresh game for each probe: no memory or activation history carries over.
    static String cast(int card,int window,int life,int library,int hand,int maniac,int otherLibrary,int seed){
        var entries=List.of(registered("A"),registered("B"));
        var rules=new GameRules(GameType.Constructed);
        var game=new Game(entries,rules,new Match(rules,entries,"Draw"));
        var p=game.getPlayers().get(0);
        var q=game.getPlayers().get(1);
        game.getPhaseHandler().devModeSet(new PhaseType[]{PhaseType.MAIN1,PhaseType.MAIN2,PhaseType.END_OF_TURN,PhaseType.UPKEEP}[window],window==2?q:p,false,5);
        p.setLife(life,null);
        var spell=make(p,SPELLS[card]);
        var mine=SpellReference.cards(p,hand-1);
        mine.add(spell);
        p.getZone(ZoneType.Hand).setCards(mine);
        q.getZone(ZoneType.Hand).setCards(SpellReference.cards(q,3));
        p.getZone(ZoneType.Library).setCards(SpellReference.cards(p,library));
        q.getZone(ZoneType.Library).setCards(SpellReference.cards(q,otherLibrary));
        var field=lands(p);
        if(maniac==1)field.add(make(p,MANIAC));
        p.getZone(ZoneType.Battlefield).setCards(field);
        q.getZone(ZoneType.Battlefield).setCards(maniac==2?List.of(make(q,MANIAC)):List.of());
        var sa=spell.getFirstSpellAbility();
        sa.setActivatingPlayer(p);
        MyRandom.setRandom(new Random(seed));
        var result=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
        var who=sa.getTargets().getFirstTargetedPlayer();
        String target=!result.willingToPlay()?"-":who==p?"self":who==q?"foe":"-";
        Integer x=sa.getXManaCostPaid();
        return (result.willingToPlay()?"cast":result.decision().name())+" "+target+" "+(card==3&&result.willingToPlay()&&x!=null?x:-1);
    }

    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        for(String type:LandReference.names) CardType.Constant.BASIC_TYPES.add(type);
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        try(var out=new PrintWriter(args[1])){
            for(String mode:List.of("Default","Cautious","Experimental","Reckless")){
                profile=mode;
                for(int seed=0;seed<4;seed++)
                for(int card=0;card<SPELLS.length;card++)
                for(int window=0;window<4;window++){
                    if(card<2&&window>1)continue;
                    for(int life:new int[]{2,5,20})for(int library:new int[]{1,3,40})for(int hand:new int[]{1,7})
                        out.printf("cast %s %d %d %d %d %d %d %s%n",mode,seed,card,window,life,library,hand,cast(card,window,life,library,hand,0,40,seed));
                }
            }
            profile="Default";
            // Laboratory Maniac on either side, with that player's library nearly empty.
            for(int card=0;card<SPELLS.length;card++)
            for(int window:new int[]{1,2}){
                if(card<2&&window>1)continue;
                for(int side=0;side<2;side++)for(int maniac=0;maniac<2;maniac++)
                for(int library=0;library<=2;library++)for(int hand:new int[]{1,7}){
                    int owner=maniac==0?0:side+1;
                    String row=side==0?cast(card,window,20,library,hand,owner,40,0):cast(card,window,20,40,hand,owner,library,0);
                    out.printf("maniac %d %d %d %d %d %d %s%n",card,window,side,maniac,library,hand,row);
                }
            }
            // Necropotence with or without our Bargain and an opposing Black Vise.
            for(int bargain=0;bargain<2;bargain++)for(int vise=0;vise<2;vise++)
            for(int hand=0;hand<=8;hand++)for(int pending:new int[]{0,1})for(int library:new int[]{0,3})
            for(int phase=0;phase<4;phase++){
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Necro"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                game.getPhaseHandler().devModeSet(phase==0?PhaseType.MAIN1:phase==3?PhaseType.END_OF_TURN:PhaseType.MAIN2,phase<2?p:q,false,6);
                var necro=make(p,NECRO);
                var field=new ArrayList<Card>(List.of(necro));
                if(bargain==1)field.add(make(p,BARGAIN));
                p.getZone(ZoneType.Battlefield).setCards(field);
                q.getZone(ZoneType.Battlefield).setCards(vise==1?List.of(make(q,VISE)):List.of());
                p.getZone(ZoneType.Library).setCards(SpellReference.cards(p,library));
                p.getZone(ZoneType.Hand).setCards(SpellReference.cards(p,hand));
                var exile=SpellReference.cards(p,pending);
                p.getZone(ZoneType.Exile).setCards(exile);
                for(var c:exile){c.setFaceDown(true);c.setExiledWith(necro);}
                out.printf("necro %d %d %d %d %d %d %b%n",bargain,vise,hand,pending,library,phase,SpecialCardAi.Necropotence.consider(p,null).willingToPlay());
            }
            // Yawgmoth's Bargain through DrawAi, with and without a Black Vise.
            for(int vise=0;vise<2;vise++)for(int hand=0;hand<=8;hand++)for(int library:new int[]{0,3})
            for(int phase=0;phase<4;phase++){
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Bargain"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                game.getPhaseHandler().devModeSet(phase==0?PhaseType.MAIN1:phase==1?PhaseType.MAIN2:phase==2?PhaseType.END_OF_TURN:PhaseType.MAIN2,phase<2?p:q,false,6);
                var bargain=make(p,BARGAIN);
                p.getZone(ZoneType.Battlefield).setCards(List.of(bargain));
                q.getZone(ZoneType.Battlefield).setCards(vise==1?List.of(make(q,VISE)):List.of());
                p.getZone(ZoneType.Library).setCards(SpellReference.cards(p,library));
                p.getZone(ZoneType.Hand).setCards(SpellReference.cards(p,hand));
                var sa=bargain.getSpellAbilities().stream().filter(a->a.isActivatedAbility()).findFirst().get();
                sa.setActivatingPlayer(p);
                MyRandom.setRandom(new Random(7));
                out.printf("bargain %d %d %d %d %b%n",vise,hand,library,phase,SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay());
            }
            // AiController.chooseNumber: GainLife (Truce) and OptionalDraw.
            {
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Number"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                game.getPhaseHandler().devModeSet(PhaseType.MAIN2,p,false,6);
                var host=make(p,"Name:Truce","ManaCost:2 W","Types:Instant","Oracle:Truce.");
                var truce=AbilityFactory.getAbility("SP$ Draw | Defined$ Player | Upto$ True | NumCards$ 2 | AILogic$ GainLife | SpellDescription$ Draw.",host);
                var optional=AbilityFactory.getAbility("SP$ Draw | Defined$ You | Upto$ True | NumCards$ 3 | AILogic$ OptionalDraw | SpellDescription$ Draw.",host);
                truce.setActivatingPlayer(p);
                optional.setActivatingPlayer(p);
                for(int who=0;who<2;who++)for(int life:new int[]{1,4,5,6,20})for(int hand=0;hand<=8;hand++){
                    var player=who==0?p:q;
                    player.setLife(life,null);
                    player.getZone(ZoneType.Hand).setCards(SpellReference.cards(player,hand));
                    int n=((PlayerControllerAi)player.getController()).getAi().chooseNumber(truce,"",0,2);
                    out.printf("truce %d %d %d %d%n",who,life,hand,n);
                }
                p.setLife(20,null);
                q.setLife(20,null);
                for(int maniac=0;maniac<2;maniac++)for(int library=0;library<=4;library++)for(int hand:new int[]{0,5,7,8}){
                    p.getZone(ZoneType.Battlefield).setCards(maniac==1?List.of(make(p,MANIAC)):List.of());
                    p.getZone(ZoneType.Library).setCards(SpellReference.cards(p,library));
                    p.getZone(ZoneType.Hand).setCards(SpellReference.cards(p,hand));
                    int n=((PlayerControllerAi)p.getController()).getAi().chooseNumber(optional,"",0,3);
                    out.printf("optional %d %d %d %d%n",maniac,library,hand,n);
                }
            }
        }
    }
}
