// SPDX-License-Identifier: GPL-3.0-or-later
// PlayAi, the ReplaySpell logic of PumpAi, DiscoverAi.confirmAction, the
// Miracle trigger of RevealAi and PeekAndRevealAi's InstantOrSorcery
// confirmation. The card scripts are read from the pinned checkout.
// Rows start with a section letter, the profile, the seed and the window
// (0 our first main phase, 1 opposing upkeep, 2 opposing draw step,
// 3 opposing end step).
//   S profile seed window graveyard opposing stack mandatory -> willing target
//   D profile seed window card opposing -> confirm
//   M profile seed window ours opposing plains -> willing
//   V profile seed window top -> confirm
//   H profile seed window exiled power stack -> willing
//   I profile seed window imprinted stack -> willing chosen
import forge.ai.*;
import forge.ai.ability.*;
import forge.card.*;
import forge.game.*;
import forge.game.ability.AbilityFactory;
import forge.game.card.Card;
import forge.game.card.CardCollection;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.spellability.SpellAbility;
import forge.game.trigger.TriggerType;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.nio.file.*;
import java.util.*;

public class PlayReference extends ControlReference {
    static String res;

    static Card load(Player owner,String file)throws Exception{
        var lines=new ArrayList<>(Files.readAllLines(Path.of(res,"cardsfolder",file.substring(0,1),file+".txt")));
        lines.removeIf(String::isBlank);
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),owner);
    }

    // B Lightning Bolt, C Counterspell, M Murder, T Terminus, L Forest,
    // digits are vanilla creatures of that size and mana value.
    static Card card(Player owner,char k)throws Exception{
        return switch(k){
            case 'B'->load(owner,"lightning_bolt");
            case 'C'->load(owner,"counterspell");
            case 'M'->load(owner,"murder");
            case 'T'->load(owner,"terminus");
            case 'L'->LandReference.land(owner,4);
            default->CurveReference.card(owner,k-'0');
        };
    }

    static List<Card> cards(Player owner,String group)throws Exception{
        var list=new ArrayList<Card>();
        for(char k:group.toCharArray())if(k!='-')list.add(card(owner,k));
        return list;
    }

    // Two Islands, a Mountain and the extra lands named by the string.
    static List<Card> lands(Player p,String extra){
        var list=new ArrayList<Card>(List.of(LandReference.land(p,1),LandReference.land(p,1),LandReference.land(p,3)));
        for(char k:extra.toCharArray())list.add(LandReference.land(p,"WUBRG".indexOf(k)));
        return list;
    }

    static void creatures(Player q,int n){
        var list=new ArrayList<Card>();
        for(int i=0;i<n;i++){
            var c=CurveReference.card(q,2);
            c.setSickness(false);
            list.add(c);
        }
        q.getZone(ZoneType.Battlefield).setCards(list);
    }

    static SpellAbility trigger(Card host,Player p,TriggerType mode){
        var t=host.getTriggers().stream().filter(x->x.getMode()==mode).findFirst().get();
        var sa=t.ensureAbility();
        sa.setActivatingPlayer(p);
        return sa;
    }

    static void window(Game game,Player p,Player q,int w){
        var steps=new PhaseType[]{PhaseType.MAIN1,PhaseType.UPKEEP,PhaseType.DRAW,PhaseType.END_OF_TURN};
        game.getPhaseHandler().devModeSet(steps[w],w==0?p:q,false,7);
    }

    // An opposing instant that draws two cards, cast in response.
    static void stack(Game game,Player q,boolean on){
        if(!on)return;
        var spell=fixture(q,false,0,0,"");
        spell.setType(CardType.parse("Instant",false));
        spell.setManaCost(forge.card.mana.ManaCost.get(2));
        spell.setName("Spell");
        var sa=AbilityFactory.getAbility("SP$ Draw | NumCards$ 2 | Cost$ 2 | SpellDescription$ Draw.",spell);
        sa.setActivatingPlayer(q);
        game.getStack().add(sa);
        if(game.getStack().isEmpty())throw new AssertionError("stack");
    }

    static Game game(String mode){
        profile=mode;
        var entries=List.of(registered("A"),registered("B"));
        var rules=new GameRules(GameType.Constructed);
        var game=new Game(entries,rules,new Match(rules,entries,"Play"));
        game.setAge(GameStage.Play);
        return game;
    }

    static String name(Card c){
        return c==null?"-":c.getName().replace(' ','_');
    }

    public static void main(String[] args)throws Exception{
        res=args[0];
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        for(String type:LandReference.names)CardType.Constant.BASIC_TYPES.add(type);
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        try(var out=new PrintWriter(args[1])){
            for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                for(int st=0;st<2;st++){
                    // Snapcaster Mage: PumpAi with ReplaySpell.
                    var game=game(mode);
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    stack(game,q,st==1);
                    var snap=load(p,"snapcaster_mage");
                    var field=lands(p,"");
                    field.add(0,snap);
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    var sa=trigger(snap,p,TriggerType.ChangesZone);
                    for(String grave:List.of("-","B","C","BC"))
                    for(int opp=0;opp<2;opp++){
                        p.getZone(ZoneType.Graveyard).setCards(cards(p,grave));
                        creatures(q,opp);
                        for(int w=0;w<4;w++)for(int mandatory=0;mandatory<2;mandatory++)for(int seed=0;seed<4;seed++){
                            window(game,p,q,w);
                            sa.resetTargets();
                            MyRandom.setRandom(new Random(seed));
                            boolean will=SpellApiToAi.Converter.get(sa).doTrigger(p,sa,mandatory==1);
                            out.printf("S %s %d %d %s %d %d %d %d %s%n",mode,seed,w,grave,opp,st,mandatory,
                                will?1:0,name(will?sa.getTargets().getFirstTargetedCard():null));
                        }
                    }
                }
                {
                    // Geological Appraiser: DiscoverAi.confirmAction.
                    var game=game(mode);
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    var host=load(p,"geological_appraiser");
                    var field=lands(p,"");
                    field.add(0,host);
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    var sa=trigger(host,p,TriggerType.ChangesZone);
                    for(char k:"L2MB".toCharArray())for(int opp=0;opp<2;opp++){
                        var c=card(p,k);
                        p.getZone(ZoneType.Exile).setCards(List.of(c));
                        creatures(q,opp);
                        for(int w=0;w<4;w++)for(int seed=0;seed<4;seed++){
                            window(game,p,q,w);
                            MyRandom.setRandom(new Random(seed));
                            boolean yes=new DiscoverAi().confirmAction(p,sa,null,"",Map.of("Card",c));
                            out.printf("D %s %d %d %c %d %d%n",mode,seed,w,k,opp,yes?1:0);
                        }
                    }
                }
                {
                    // Terminus: the Miracle trigger of RevealAi.
                    var game=game(mode);
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    var host=load(p,"terminus");
                    p.getZone(ZoneType.Hand).setCards(List.of(host));
                    var sa=trigger(host,p,TriggerType.Drawn);
                    for(int ours=0;ours<3;ours++)for(int opp=0;opp<4;opp++)for(int plains=0;plains<2;plains++){
                        var field=lands(p,plains==1?"W":"");
                        for(int i=0;i<ours;i++){
                            var c=CurveReference.card(p,2);
                            c.setSickness(false);
                            field.add(c);
                        }
                        p.getZone(ZoneType.Battlefield).setCards(field);
                        creatures(q,opp);
                        for(int w=0;w<4;w++)for(int seed=0;seed<4;seed++){
                            window(game,p,q,w);
                            MyRandom.setRandom(new Random(seed));
                            boolean will=SpellApiToAi.Converter.get(sa).doTrigger(p,sa,false);
                            out.printf("M %s %d %d %d %d %d %d%n",mode,seed,w,ours,opp,plains,will?1:0);
                        }
                    }
                }
                {
                    // Delver of Secrets: PeekAndRevealAi InstantOrSorcery.
                    var game=game(mode);
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    var host=load(p,"delver_of_secrets_insectile_aberration");
                    var field=lands(p,"");
                    field.add(0,host);
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    var sa=trigger(host,p,TriggerType.Phase);
                    for(char k:"BTCL2".toCharArray()){
                        var top=card(p,k);
                        p.getZone(ZoneType.Library).setCards(List.of(top));
                        for(int w=0;w<4;w++)for(int seed=0;seed<4;seed++){
                            window(game,p,q,w);
                            MyRandom.setRandom(new Random(seed));
                            boolean yes=new PeekAndRevealAi().confirmAction(p,sa,null,"",Map.of("Revealed",new CardCollection(top)));
                            out.printf("V %s %d %d %c %d%n",mode,seed,w,k,yes?1:0);
                        }
                    }
                }
                for(int st=0;st<2;st++){
                    // Mosswort Bridge: PlayAi with a Hideaway card.
                    var game=game(mode);
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    stack(game,q,st==1);
                    var host=load(p,"mosswort_bridge");
                    var sa=host.getSpellAbilities().stream().filter(a->a.getApi()==forge.game.ability.ApiType.Play).findFirst().get();
                    sa.setActivatingPlayer(p);
                    for(String exiled:List.of("-","L","2","B"))for(int power=0;power<2;power++){
                        var field=lands(p,"GG");
                        field.add(0,host);
                        if(power==1){
                            var big=CurveReference.card(p,9);
                            big.setSickness(false);
                            field.add(big);
                            field.add(CurveReference.card(p,1));
                        }
                        p.getZone(ZoneType.Battlefield).setCards(field);
                        host.clearExiledCards();
                        var hidden=cards(p,exiled);
                        p.getZone(ZoneType.Exile).setCards(hidden);
                        for(Card c:hidden){
                            host.addExiledCard(c);
                            c.setExiledWith(host);
                        }
                        creatures(q,0);
                        for(int w=0;w<4;w++)for(int seed=0;seed<4;seed++){
                            window(game,p,q,w);
                            MyRandom.setRandom(new Random(seed));
                            boolean will=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
                            out.printf("H %s %d %d %s %d %d %d%n",mode,seed,w,exiled,power,st,will?1:0);
                        }
                    }
                }
                for(int st=0;st<2;st++){
                    // Isochron Scepter: PlayAi and chooseSingleCard.
                    var game=game(mode);
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    stack(game,q,st==1);
                    var host=load(p,"isochron_scepter");
                    var sa=host.getSpellAbilities().stream().filter(a->a.getApi()==forge.game.ability.ApiType.Play).findFirst().get();
                    sa.setActivatingPlayer(p);
                    var field=lands(p,"");
                    field.add(0,host);
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    for(String imprinted:List.of("-","B","C"))for(int opp=0;opp<2;opp++){
                        host.clearExiledCards();
                        host.clearImprintedCards();
                        var hidden=cards(p,imprinted);
                        p.getZone(ZoneType.Exile).setCards(hidden);
                        for(Card c:hidden){
                            host.addExiledCard(c);
                            host.addImprintedCard(c);
                            c.setExiledWith(host);
                        }
                        creatures(q,opp);
                        for(int w=0;w<4;w++)for(int seed=0;seed<4;seed++){
                            window(game,p,q,w);
                            MyRandom.setRandom(new Random(seed));
                            boolean will=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
                            MyRandom.setRandom(new Random(seed));
                            var chosen=new PlayAi().chooseSingleCard(p,sa,new CardCollection(hidden),true,null,null);
                            out.printf("I %s %d %d %s %d %d %d %s%n",mode,seed,w,imprinted,opp,st,will?1:0,name(chosen));
                        }
                    }
                }
            }
        }
    }
}
