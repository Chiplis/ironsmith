// SPDX-License-Identifier: GPL-3.0-or-later
// ComputerUtil.isETBprevented through its callers: ManifestAi and CloakAi
// (the face-down copy of the top card of the library) and the untargeted
// known-origin return of Reassembling Skeleton from our graveyard. The
// battlefield holds no prohibition, Grafdigger's Cage (theirs or ours),
// Containment Priest (a ReplaceWith exile, not CantHappen), Soulless
// Jailer (permanent cards in graveyards) or Worms of the Earth (lands).
// Reanimate checks that a targeted return does not consult the check.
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
import java.nio.file.*;
import java.util.*;

public class EtbPreventedReference extends ZoneReference {
    static final String[] PROHIBITORS={"-","grafdiggers_cage","grafdiggers_cage","containment_priest","soulless_jailer","worms_of_the_earth"};

    static Card real(Player owner,String file){
        return Card.fromPaperCard(new PaperCard(script(file),"TST",CardRarity.Common),owner);
    }

    // The prohibitor for index k: Cage is ours for k == 2, every other
    // one is the opponent's.
    static void prohibit(Player p,Player q,int k,List<Card> mine,List<Card> theirs){
        if(k==0)return;
        var c=real(k==2?p:q,PROHIBITORS[k]);
        c.setSickness(false);
        (k==2?mine:theirs).add(c);
    }

    static Card top(Player p,int type){
        var lines=new ArrayList<>(List.of("Name:Candidate","ManaCost:"+(type==3?"no cost":"2"),
            "Types:"+new String[]{"Creature","Artifact","Instant","Basic Land Forest"}[type],"Oracle:Probe."));
        if(type==0)lines.add("PT:2/2");
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),p);
    }

    public static void main(String[] args)throws Exception{
        res=args[0];
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        for(String t:List.of("Forest","Swamp","Island","Mountain","Plains"))CardType.Constant.BASIC_TYPES.add(t);
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        try(var out=new PrintWriter(args[1])){
            // Manifest and Cloak of the top card in our second main phase.
            var cases=new Random(41);
            for(String api:List.of("Manifest","Cloak"))
            for(int k=0;k<PROHIBITORS.length;k++)
            for(int type=0;type<4;type++)
            for(int known=0;known<2;known++){
                var game=game();
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                game.getPhaseHandler().devModeSet(PhaseType.MAIN2,p,false,6);
                var mine=new ArrayList<Card>();
                var theirs=new ArrayList<Card>();
                prohibit(p,q,k,mine,theirs);
                p.getZone(ZoneType.Battlefield).setCards(mine);
                q.getZone(ZoneType.Battlefield).setCards(theirs);
                var library=new ArrayList<Card>();
                library.add(top(p,type));
                for(int i=0;i<8;i++)library.add(top(p,3));
                p.getZone(ZoneType.Library).setCards(library);
                if(known==1)library.get(0).addMayLookTemp(p);
                var spell=fixture(p,false,0,0,"");
                spell.setType(CardType.parse("Sorcery",false));
                spell.setManaCost(forge.card.mana.ManaCost.get(2));
                p.getZone(ZoneType.Hand).setCards(List.of(spell));
                var sa=forge.game.ability.AbilityFactory.getAbility("SP$ "+api+" | Cost$ 2 | Amount$ 1 | Defined$ TopOfLibrary | DefinedPlayer$ You | SpellDescription$ Test.",spell);
                sa.setActivatingPlayer(p);
                int seed=cases.nextInt(1000000);
                MyRandom.setRandom(new Random(seed));
                var result=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                out.printf("M %s %d %d %d %d %d %d%n",api,k,type,known,seed,
                    result.willingToPlay()?1:0,MyRandom.getRandom().nextInt(100));
            }
            // Reassembling Skeleton's return and Reanimate.
            final PhaseType[] WINDOWS={PhaseType.MAIN1,PhaseType.MAIN2,PhaseType.MAIN1,PhaseType.END_OF_TURN};
            for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                for(int ability=0;ability<2;ability++)
                for(int k=0;k<PROHIBITORS.length;k++)
                for(int window=0;window<WINDOWS.length;window++){
                    var game=game();
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    game.getPhaseHandler().devModeSet(WINDOWS[window],window<2?p:q,false,7);
                    var mine=cards(p,"SS");
                    var theirs=new ArrayList<Card>();
                    prohibit(p,q,k,mine,theirs);
                    for(var c:mine)c.setSickness(false);
                    p.getZone(ZoneType.Battlefield).setCards(mine);
                    q.getZone(ZoneType.Battlefield).setCards(theirs);
                    var skeleton=real(p,"reassembling_skeleton");
                    var grave=new ArrayList<Card>(List.of(skeleton));
                    grave.addAll(cards(p,"5"));
                    p.getZone(ZoneType.Graveyard).setCards(grave);
                    p.getZone(ZoneType.Library).setCards(cards(p,"SSSS"));
                    q.getZone(ZoneType.Library).setCards(cards(q,"SSSS"));
                    SpellAbility sa;
                    if(ability==0){
                        p.getZone(ZoneType.Hand).setCards(List.of());
                        sa=skeleton.getSpellAbilities().stream().filter(a->a.getApi()==forge.game.ability.ApiType.ChangeZone).findFirst().orElseThrow();
                    }else{
                        var host=real(p,"reanimate");
                        p.getZone(ZoneType.Hand).setCards(List.of(host));
                        sa=host.getFirstSpellAbility();
                    }
                    sa.setActivatingPlayer(p);
                    for(int seed=0;seed<2;seed++){
                        sa.resetTargets();
                        MyRandom.setRandom(new Random(seed));
                        var decision=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                        var target=sa.getTargets().getFirstTargetedCard();
                        String chosen=target==null?"-":target.getName().equals("Reassembling Skeleton")?"R":key(target);
                        out.printf("Z %s %d %d %d %d %d %s %s%n",mode,ability,k,window,seed,
                            decision.willingToPlay()?1:0,decision.decision(),decision.willingToPlay()?chosen:"-");
                    }
                }
            }
        }
    }
}
