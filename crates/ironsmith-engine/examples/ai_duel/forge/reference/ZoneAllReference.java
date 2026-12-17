// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.ability.ApiType;
import forge.game.card.Card;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.spellability.SpellAbility;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

// ChangeZoneAllAi outside the battlefield origin (WipeReference covers
// mass bounce and exile from the battlefield).
//
// A rows: Relic of Progenitus and Scavenger Grounds (ExileGraveyards),
// Tormod's Crypt (a targeted graveyard exile), and in our first main
// phase Twilight's Call (graveyards to the battlefield), Rise of the Dark
// Realms (the same under our control), Ghastly Conscription
// (ManifestCreatsFromGraveyard), each player shuffling their hand into
// their library, and returning our creature cards from our graveyard to
// our hand. Each row records the play decision and the targeted player.
// Windows: our first main phase, the opponent's end step, our end step.
// B rows: Bag of Holding (DiscardAllAndRetExiled.noDiscard.minAdv2) and
// Bomat Courier (DiscardAllAndRetExiled.minAdv2) by the number of cards
// exiled with the source and our hand size.
// D rows: Shadow of the Grave (RetDiscardedThisTurn) by the number of
// cards we discarded this turn.
// L rows: shuffling our graveyard into our library (Card.YouOwn) by the
// sizes of both zones, with and without Living Death in our hand.
// T rows: doTrigger for optional upkeep triggers on the A boards: exile
// all cards from target player's graveyard, put all creature cards from
// all graveyards onto the battlefield under our control (GainControl),
// and return all creature cards from our graveyard to the battlefield.
public class ZoneAllReference extends ControlReference {
    static final String[] OURS={"-","1","4","LAIS","25"};
    static final String[] THEIRS={"-","1","11111","LAIS","LAI","5","LLLLLLL","2244"};
    static final String[] PROFILES={"Default","Cautious","Experimental","Reckless"};

    static Card synth(Player owner,String name,String cost,String types,String... extra){
        var lines=new ArrayList<>(List.of("Name:"+name,"ManaCost:"+cost,"Types:"+types,"Oracle:Test."));
        lines.addAll(List.of(extra));
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),owner);
    }

    static List<Card> grave(Player owner,String pattern){
        var list=new ArrayList<Card>();
        for(char k:pattern.toCharArray()){
            switch(k){
                case '-' -> {}
                case 'L' -> list.add(LandReference.land(owner,4));
                case 'A' -> list.add(synth(owner,"Probe Artifact","2","Artifact"));
                case 'I' -> list.add(synth(owner,"Probe Instant","1","Instant"));
                case 'S' -> list.add(synth(owner,"Probe Sorcery","1","Sorcery"));
                default -> list.add(CurveReference.card(owner,k-'0'));
            }
        }
        owner.getZone(ZoneType.Graveyard).setCards(list);
        return list;
    }

    static List<Card> lands(Player owner,int n){
        var list=new ArrayList<Card>();
        for(int i=0;i<n;i++)list.add(LandReference.land(owner,2));
        return list;
    }

    static Game game(){
        var entries=List.of(registered("A"),registered("B"));
        var rules=new GameRules(GameType.Constructed);
        var game=new Game(entries,rules,new Match(rules,entries,"ZoneAll"));
        game.setAge(GameStage.Play);
        return game;
    }

    static void window(Game game,int w){
        var p=game.getPlayers().get(0);
        var q=game.getPlayers().get(1);
        game.getPhaseHandler().devModeSet(w==0?PhaseType.MAIN1:PhaseType.END_OF_TURN,w==1?q:p,false,7);
    }

    static SpellAbility ability(Card card,ApiType api){
        for(var sa:card.getSpellAbilities()){
            if(sa.getApi()==api)return sa;
        }
        throw new AssertionError(card.getName()+" "+api);
    }

    static Card card(Player owner,int card){
        return switch(card){
            case 0 -> ManaOrderReference.card(owner,"relic_of_progenitus");
            case 1 -> ManaOrderReference.card(owner,"scavenger_grounds");
            case 2 -> ManaOrderReference.card(owner,"tormods_crypt");
            case 3 -> ManaOrderReference.card(owner,"twilights_call");
            case 4 -> ManaOrderReference.card(owner,"rise_of_the_dark_realms");
            case 5 -> ManaOrderReference.card(owner,"ghastly_conscription");
            case 6 -> synth(owner,"Probe Hand","1","Sorcery",
                "A:SP$ ChangeZoneAll | ChangeType$ Card | Origin$ Hand | Destination$ Library | Shuffle$ True | SpellDescription$ Each player shuffles their hand into their library.");
            default -> synth(owner,"Probe Grave Hand","1","Sorcery",
                "A:SP$ ChangeZoneAll | ChangeType$ Creature.YouOwn | Origin$ Graveyard | Destination$ Hand | SpellDescription$ Return all creature cards from your graveyard to your hand.");
        };
    }

    static boolean play(Player p,SpellAbility sa,int seed){
        sa.setActivatingPlayer(p);
        sa.resetTargets();
        MyRandom.setRandom(new Random(seed));
        return SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
    }

    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        for(String type:LandReference.names)CardType.Constant.BASIC_TYPES.add(type);
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        ManaOrderReference.res=args[0];
        try(var out=new PrintWriter(args[1])){
            for(String mode:PROFILES){
                profile=mode;
                for(int card=0;card<8;card++)
                for(int w=0;w<3;w++){
                    if(card>=3&&w!=0)continue;
                    for(int ours=0;ours<OURS.length;ours++)
                    for(int theirs=0;theirs<THEIRS.length;theirs++)
                    for(int seed=0;seed<4;seed++){
                        var game=game();
                        var p=game.getPlayers().get(0);
                        var q=game.getPlayers().get(1);
                        window(game,w);
                        grave(p,OURS[ours]);
                        grave(q,THEIRS[theirs]);
                        p.getZone(ZoneType.Library).setCards(lands(p,20));
                        q.getZone(ZoneType.Library).setCards(lands(q,20));
                        var host=card(p,card);
                        var field=lands(p,9);
                        if(card<3)field.add(host);
                        else p.getZone(ZoneType.Hand).setCards(List.of(host));
                        p.getZone(ZoneType.Battlefield).setCards(field);
                        var sa=card<3?ability(host,ApiType.ChangeZoneAll):host.getFirstSpellAbility();
                        boolean will=play(p,sa,seed);
                        var target=sa.getTargets().getFirstTargetedPlayer();
                        out.printf("A %s %d %d %d %d %d %d %d%n",mode,card,w,ours,theirs,seed,will?1:0,
                            will&&target!=null?game.getPlayers().indexOf(target):-1);
                    }
                }
                for(int card=0;card<2;card++)
                for(int w=0;w<3;w++)
                for(int exiled=0;exiled<=7;exiled++)
                for(int hand:new int[]{0,1,2,3,5,7})
                for(int seed=0;seed<4;seed++){
                    var game=game();
                    var p=game.getPlayers().get(0);
                    window(game,w);
                    var host=ManaOrderReference.card(p,card==0?"bag_of_holding":"bomat_courier");
                    host.setSickness(false);
                    var field=lands(p,9);
                    field.add(host);
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    p.getZone(ZoneType.Hand).setCards(lands(p,hand));
                    var pile=lands(p,exiled);
                    for(var c:pile)c.setExiledWith(host);
                    p.getZone(ZoneType.Exile).setCards(pile);
                    p.getZone(ZoneType.Library).setCards(lands(p,20));
                    boolean will=play(p,ability(host,ApiType.ChangeZoneAll),seed);
                    out.printf("B %s %d %d %d %d %d %d%n",mode,card,w,exiled,hand,seed,will?1:0);
                }
                for(int w=0;w<3;w++)
                for(int discards=0;discards<3;discards++)
                for(int seed=0;seed<4;seed++){
                    var game=game();
                    var p=game.getPlayers().get(0);
                    window(game,w);
                    var host=ManaOrderReference.card(p,"shadow_of_the_grave");
                    p.getZone(ZoneType.Hand).setCards(List.of(host));
                    p.getZone(ZoneType.Battlefield).setCards(lands(p,9));
                    var pile=lands(p,discards);
                    p.getZone(ZoneType.Graveyard).setCards(pile);
                    p.getDiscardedThisTurn().addAll(pile);
                    boolean will=play(p,host.getFirstSpellAbility(),seed);
                    out.printf("D %s %d %d %d %d%n",mode,w,discards,seed,will?1:0);
                }
                for(int trigger=0;trigger<3;trigger++)
                for(int w=0;w<3;w++)
                for(int ours=0;ours<OURS.length;ours++)
                for(int theirs=0;theirs<THEIRS.length;theirs++){
                    var game=game();
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    window(game,w);
                    grave(p,OURS[ours]);
                    grave(q,THEIRS[theirs]);
                    var effect=switch(trigger){
                        case 0 -> "DB$ ChangeZoneAll | ValidTgts$ Player | Origin$ Graveyard | Destination$ Exile | ChangeType$ Card";
                        case 1 -> "DB$ ChangeZoneAll | Origin$ Graveyard | Destination$ Battlefield | ChangeType$ Creature | GainControl$ True";
                        default -> "DB$ ChangeZoneAll | Origin$ Graveyard | Destination$ Battlefield | ChangeType$ Creature.YouOwn";
                    };
                    var host=synth(p,"Probe Trigger","2","Enchantment",
                        "T:Mode$ Phase | Phase$ Upkeep | ValidPlayer$ You | TriggerZones$ Battlefield | OptionalDecider$ You | Execute$ TrigChange | TriggerDescription$ Probe.",
                        "SVar:TrigChange:"+effect);
                    p.getZone(ZoneType.Battlefield).setCards(List.of(host));
                    var sa=host.getTriggers().get(0).ensureAbility();
                    sa.setActivatingPlayer(p);
                    MyRandom.setRandom(new Random(7));
                    boolean will=SpellApiToAi.Converter.get(sa).doTrigger(p,sa,false);
                    out.printf("T %s %d %d %d %d %d%n",mode,trigger,w,ours,theirs,will?1:0);
                }
                for(int ours=0;ours<=6;ours++)
                for(int library:new int[]{0,3,6})
                for(int reanimator=0;reanimator<2;reanimator++)
                for(int seed=0;seed<4;seed++){
                    var game=game();
                    var p=game.getPlayers().get(0);
                    window(game,0);
                    var host=synth(p,"Probe Shuffle","1","Sorcery",
                        "A:SP$ ChangeZoneAll | ChangeType$ Card.YouOwn | Origin$ Graveyard | Destination$ Library | Shuffle$ True | SpellDescription$ Shuffle your graveyard into your library.");
                    var hand=new ArrayList<Card>(List.of(host));
                    if(reanimator==1)hand.add(ManaOrderReference.card(p,"living_death"));
                    p.getZone(ZoneType.Hand).setCards(hand);
                    p.getZone(ZoneType.Battlefield).setCards(lands(p,9));
                    p.getZone(ZoneType.Graveyard).setCards(lands(p,ours));
                    p.getZone(ZoneType.Library).setCards(lands(p,library));
                    boolean will=play(p,host.getFirstSpellAbility(),seed);
                    out.printf("L %s %d %d %d %d %d%n",mode,ours,library,reanimator,seed,will?1:0);
                }
            }
        }
    }
}
