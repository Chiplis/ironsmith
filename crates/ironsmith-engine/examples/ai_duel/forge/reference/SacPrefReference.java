// SPDX-License-Identifier: GPL-3.0-or-later
// Sacrifice and discard preferences: ComputerUtil.getCardPreference
// through chooseSacrificeType and AiController.getCardsToDiscard, and
// choosePermanentsToSacrifice for ExceptSelf, Lethal and OpponentOnly, plus
// Fleshbag Marauder: the same entry-trigger shape without an AILogic.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.card.CardCollection;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.spellability.SpellAbility;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class SacPrefReference extends ControlReference {
    static String res;

    static Card load(Player p,String file){
        try{
            var lines=java.nio.file.Files.readAllLines(java.nio.file.Path.of(res,"cardsfolder",file.substring(0,1),file+".txt"));
            return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),p);
        }catch(java.io.IOException e){
            throw new RuntimeException(e);
        }
    }

    // T token, K persist creature, G Bloodghast, W best creature,
    // X Mox, L basic land, M madness, S Squee, R flashback, C Gravecrawler.
    static Map<Character,Card> pool(Player p){
        var cards=new LinkedHashMap<Character,Card>();
        var token=fixture(p,false,1,1,"");
        token.setName("Saproling");
        token.setManaCost(forge.card.mana.ManaCost.get(0));
        token.setGamePieceType(GamePieceType.TOKEN);
        cards.put('T',token);
        cards.put('K',load(p,"kitchen_finks"));
        cards.put('G',load(p,"bloodghast"));
        cards.put('W',load(p,"craw_wurm"));
        cards.put('X',load(p,"mox_pearl"));
        cards.put('L',fixture(p,true,0,0,""));
        cards.put('M',load(p,"basking_rootwalla"));
        cards.put('S',load(p,"squee_goblin_nabob"));
        cards.put('R',load(p,"roar_of_the_wurm"));
        cards.put('C',load(p,"gravecrawler"));
        return cards;
    }

    static List<Card> pick(Map<Character,Card> pool,String letters,int mask){
        var out=new ArrayList<Card>();
        for(int i=0;i<letters.length();i++)if((mask>>i&1)!=0)out.add(pool.get(letters.charAt(i)));
        return out;
    }

    static char letter(Map<Character,Card> named,Card c){
        if(c==null)return '-';
        for(var e:named.entrySet())if(e.getValue()==c)return e.getKey();
        throw new AssertionError(c);
    }

    static SpellAbility api(Card c,forge.game.ability.ApiType api){
        for(var sa:c.getSpellAbilities())if(sa.getApi()==api)return sa;
        throw new AssertionError(c+" "+api);
    }

    public static void main(String[] args)throws Exception{
        res=args[0];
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
            for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"SacPref"));
                game.setAge(GameStage.Play);
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                game.getPhaseHandler().devModeSet(PhaseType.MAIN2,p,false,5);
                var pool=pool(p);
                var named=new LinkedHashMap<Character,Card>(pool);
                var crucible=load(p,"crucible_of_worlds");
                named.put('c',crucible);
                var altar=load(p,"ashnods_altar");
                var feeder=load(p,"carrion_feeder");
                var claws=load(p,"claws_of_gix");
                var mongrel=load(p,"wild_mongrel");
                var centaur=load(p,"accursed_centaur");
                var fleshbag=load(p,"fleshbag_marauder");
                var minsc=load(p,"minsc_boo_timeless_heroes");
                var curse=load(p,"curse_of_the_cabal");
                var theirCurse=load(q,"curse_of_the_cabal");
                named.put('a',altar);
                named.put('f',feeder);
                named.put('g',claws);
                named.put('m',mongrel);
                named.put('n',centaur);
                named.put('b',minsc);
                named.put('h',fleshbag);
                // Sacrifice costs: chooseSacrificeType -> getCardPreference(SacCost).
                String sacPool="TKGWXL";
                for(char src:new char[]{'a','f','g'}){
                    var host=named.get(src);
                    var sa=src=='a'?host.getManaAbilities().getFirst():api(host,src=='f'?forge.game.ability.ApiType.PutCounter:forge.game.ability.ApiType.GainLife);
                    sa.setActivatingPlayer(p);
                    String type=src=='g'?"Permanent":"Creature";
                    for(int c=0;c<2;c++)for(int mask=1;mask<64;mask++){
                        var board=new ArrayList<Card>();
                        board.add(host);
                        if(c==1)board.add(crucible);
                        board.addAll(pick(pool,sacPool,mask));
                        p.getZone(ZoneType.Battlefield).setCards(board);
                        p.getZone(ZoneType.Hand).setCards(List.of());
                        p.getZone(ZoneType.Library).setCards(List.of());
                        for(int seed=0;seed<4;seed++){
                            MyRandom.setRandom(new Random(seed));
                            var chosen=ComputerUtil.chooseSacrificeType(p,type,sa,null,false,1,null);
                            out.printf("S %s %c %d %d %d %c%n",mode,src,c,mask,seed,chosen==null?'-':letter(named,chosen.get(0)));
                        }
                    }
                }
                // Discard costs: getCardsToDiscard -> getCardPreference(DiscardCost).
                String handPool="MGSRLWC";
                var mongrelPump=api(mongrel,forge.game.ability.ApiType.Pump);
                mongrelPump.setActivatingPlayer(p);
                var aic=((PlayerControllerAi)p.getController()).getAi();
                for(int c=0;c<2;c++)for(int lands=0;lands<=3;lands+=3)for(int mask=1;mask<128;mask++){
                    var board=new ArrayList<Card>();
                    board.add(mongrel);
                    if(c==1)board.add(crucible);
                    for(int i=0;i<lands;i++)board.add(fixture(p,true,0,0,""));
                    p.getZone(ZoneType.Battlefield).setCards(board);
                    p.getZone(ZoneType.Hand).setCards(pick(pool,handPool,mask));
                    for(int seed=0;seed<4;seed++){
                        MyRandom.setRandom(new Random(seed));
                        var chosen=aic.getCardsToDiscard(1,new String[]{"Card"},mongrelPump);
                        out.printf("D %s %d %d %d %d %c%n",mode,c,lands,mask,seed,chosen==null||chosen.isEmpty()?'-':letter(named,chosen.get(0)));
                    }
                }
                p.getZone(ZoneType.Hand).setCards(List.of());
                // Sacrifice effects: choosePermanentsToSacrifice.
                String creaturePool="TKGW";
                var centaurSac=centaur.getTriggers().getFirst().ensureAbility();
                centaurSac.setActivatingPlayer(p);
                for(int mask=0;mask<16;mask++){
                    var board=new ArrayList<Card>();
                    board.add(centaur);
                    board.addAll(pick(pool,creaturePool,mask));
                    p.getZone(ZoneType.Battlefield).setCards(board);
                    for(int seed=0;seed<4;seed++){
                        MyRandom.setRandom(new Random(seed));
                        var chosen=ComputerUtil.choosePermanentsToSacrifice(p,new CardCollection(board),1,centaurSac,false,false);
                        out.printf("E ExceptSelf %s %d 0 0 %d %c%n",mode,mask,seed,chosen.isEmpty()?'-':letter(named,chosen.get(0)));
                    }
                }
                // Same entry-trigger shape without AILogic: each player sacrifices.
                var fleshbagSac=fleshbag.getTriggers().getFirst().ensureAbility();
                fleshbagSac.setActivatingPlayer(p);
                for(int mask=0;mask<16;mask++){
                    var board=new ArrayList<Card>();
                    board.add(fleshbag);
                    board.addAll(pick(pool,creaturePool,mask));
                    p.getZone(ZoneType.Battlefield).setCards(board);
                    for(int seed=0;seed<4;seed++){
                        MyRandom.setRandom(new Random(seed));
                        var chosen=ComputerUtil.choosePermanentsToSacrifice(p,new CardCollection(board),1,fleshbagSac,false,false);
                        out.printf("E EachPlayer %s %d 0 0 %d %c%n",mode,mask,seed,chosen.isEmpty()?'-':letter(named,chosen.get(0)));
                    }
                }
                var minscSac=api(minsc,forge.game.ability.ApiType.Sacrifice);
                minscSac.setActivatingPlayer(p);
                for(int life:new int[]{20,6,3})for(int enemy:new int[]{0,2,5})for(int mask=1;mask<16;mask++){
                    var board=new ArrayList<Card>();
                    board.add(minsc);
                    var creatures=pick(pool,creaturePool,mask);
                    board.addAll(creatures);
                    p.getZone(ZoneType.Battlefield).setCards(board);
                    q.setLife(life,null);
                    q.getZone(ZoneType.Battlefield).setCards(enemy==0?List.of():List.of(fixture(q,false,enemy,enemy,"")));
                    for(int seed=0;seed<4;seed++){
                        MyRandom.setRandom(new Random(seed));
                        var chosen=ComputerUtil.choosePermanentsToSacrifice(p,new CardCollection(creatures),1,minscSac,false,false);
                        out.printf("E Lethal %s %d %d %d %d %c%n",mode,mask,life,enemy,seed,chosen.isEmpty()?'-':letter(named,chosen.get(0)));
                    }
                }
                q.setLife(20,null);
                q.getZone(ZoneType.Battlefield).setCards(List.of());
                for(int owner=0;owner<2;owner++){
                    var host=owner==0?curse:theirCurse;
                    (owner==0?p:q).getZone(ZoneType.Exile).setCards(List.of(host));
                    SpellAbility curseSac=null;
                    for(var t:host.getTriggers())if("OpponentOnly".equals(t.ensureAbility().getParam("AILogic")))curseSac=t.ensureAbility();
                    curseSac.setActivatingPlayer(owner==0?p:q);
                    for(int mask=1;mask<64;mask++){
                        var board=pick(pool,sacPool,mask);
                        p.getZone(ZoneType.Battlefield).setCards(board);
                        for(int seed=0;seed<4;seed++){
                            MyRandom.setRandom(new Random(seed));
                            var chosen=ComputerUtil.choosePermanentsToSacrifice(p,new CardCollection(board),1,curseSac,false,true);
                            out.printf("E OpponentOnly %s %d %d 0 %d %c%n",mode,mask,owner,seed,chosen.isEmpty()?'-':letter(named,chosen.get(0)));
                        }
                    }
                    (owner==0?p:q).getZone(ZoneType.Exile).setCards(List.of());
                }
            }
        }
    }
}
