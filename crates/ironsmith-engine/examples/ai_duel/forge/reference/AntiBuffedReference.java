// SPDX-License-Identifier: GPL-3.0-or-later
// The AntiBuffedBy hint of ComputerUtil.castPermanentInMain1: a permanent
// spell is cast in our first main phase when a card on the weakest
// opponent's battlefield names it in AntiBuffedBy. The opposing cards are
// the real Forge scripts carrying the hint, plus unhinted negatives (a
// vanilla creature, Fervor, Angel's Feather). Our hand holds one of a
// green 2/2, a white 2/2, a green 2/2 Sliver or an artifact with an
// activated ability. Seats: 0 is a duel, 1 a three-player game where the
// opposing card belongs to the weakest opponent, 2 one where it belongs
// to the other opponent.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.spellability.SpellAbility;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class AntiBuffedReference extends Reference {
    static final String[] OPPOSING={"-","straw_golem","timid_drake","mogg_squad","mass_hysteria",
        "concordant_crossroads","heart_sliver","reflex_sliver","skittish_kavu","kavu_runner",
        "adamaro_first_to_desire","ogre_recluse","drooling_ogre","desecration_elemental","ebon_drake",
        "blind_creeper","wretched_anurid","vanilla","fervor","angels_feather"};
    static final Map<Character,List<String>> HAND=new LinkedHashMap<>();
    static{
        HAND.put('B',List.of("Name:Bear","ManaCost:1 G","Types:Creature Bear","PT:2/2"));
        HAND.put('W',List.of("Name:Knight","ManaCost:1 W","Types:Creature Knight","PT:2/2"));
        HAND.put('S',List.of("Name:Sliver","ManaCost:1 G","Types:Creature Sliver","PT:2/2"));
        HAND.put('A',List.of("Name:Trinket","ManaCost:2","Types:Artifact",
            "A:AB$ GainLife | Cost$ 1 T | LifeAmount$ 1 | SpellDescription$ You gain 1 life."));
    }

    static Card make(List<String> script,Player owner){
        var lines=new ArrayList<>(script);
        if(lines.stream().noneMatch(l->l.startsWith("Oracle:")))lines.add("Oracle:Test.");
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),owner);
    }

    static Card opposing(String res,String name,Player owner){
        if(name.equals("vanilla"))return make(List.of("Name:Vanilla","ManaCost:2 R","Types:Creature Ogre","PT:3/3"),owner);
        var path=res+"/cardsfolder/"+name.charAt(0)+"/"+name+".txt";
        return make(FileUtil.readFile(path),owner);
    }

    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        for(String type:LandReference.names)CardType.Constant.BASIC_TYPES.add(type);
        // Without the type lists a subtype such as Sliver doesn't parse.
        CardType.Constant.CREATURE_TYPES.addAll(List.of("Bear","Knight","Sliver","Golem","Drake","Goblin",
            "Ogre","Warrior","Kavu","Spirit","Elemental","Zombie","Beast","Frog"));
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        try(var out=new PrintWriter(args[1])){
            for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                for(int seat=0;seat<3;seat++){
                    var entries=seat==0?List.of(registered("A"),registered("B"))
                        :List.of(registered("A"),registered("B"),registered("C"));
                    var rules=new GameRules(GameType.Constructed);
                    var game=new Game(entries,rules,new Match(rules,entries,"AntiBuffed"));
                    game.setAge(GameStage.Play);
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    Player r=seat==0?null:game.getPlayers().get(2);
                    for(int o=0;o<OPPOSING.length;o++)for(var hand:HAND.entrySet()){
                        var mine=new ArrayList<Card>();
                        for(int i=0;i<2;i++)mine.add(LandReference.land(p,0));
                        for(int i=0;i<2;i++)mine.add(LandReference.land(p,4));
                        // The holder of the opposing card; the weakest
                        // opponent has 10 life.
                        Player holder=seat==2?r:q;
                        var theirs=new ArrayList<Card>();
                        if(o>0)theirs.add(opposing(args[0],OPPOSING[o],holder));
                        p.getZone(ZoneType.Battlefield).setCards(mine);
                        q.getZone(ZoneType.Battlefield).setCards(seat==2?List.of():theirs);
                        if(r!=null)r.getZone(ZoneType.Battlefield).setCards(seat==2?theirs:List.of());
                        for(Card t:theirs)t.setSickness(false);
                        var card=make(hand.getValue(),p);
                        p.getZone(ZoneType.Hand).setCards(List.of(card));
                        p.setLife(20,null);
                        q.setLife(seat==0?20:10,null);
                        if(r!=null)r.setLife(20,null);
                        game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,7);
                        game.getPhaseHandler().setCombat(null);
                        game.getAction().checkStaticAbilities();
                        SpellAbility sa=card.getSpellPermanent();
                        sa.setActivatingPlayer(p);
                        MyRandom.setRandom(new Random(0));
                        var decision=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                        String result=decision.willingToPlay()?"cast":decision.decision().name();
                        out.printf("%s %d %s %c %s%n",mode,seat,OPPOSING[o],hand.getKey(),result);
                    }
                }
            }
        }
    }
}
