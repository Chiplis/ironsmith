// SPDX-License-Identifier: GPL-3.0-or-later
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

// TapAi, TapAiBase and TapAllAi on synthetic boards. Rows: ability,
// opposing board, own board, window, profile, seed, decision and targets
// (indices into the opposing then own battlefield, or a player).
public class TapReference extends ControlReference {
    static Card make(Player owner,String... lines){
        var all=new ArrayList<>(List.of(lines));
        all.add("Oracle:Test.");
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(all),"TST",CardRarity.Common),owner);
    }

    static Card piece(Player owner,char k){
        return switch(k){
            case '1','2','4'->CurveReference.card(owner,k-'0');
            case 'T'->{var c=CurveReference.card(owner,2);c.setTapped(true);yield c;}
            case 'S'->CurveReference.card(owner,4);
            case 'R'->make(owner,"Name:Rock","ManaCost:2","Types:Artifact","A:AB$ Mana | Cost$ T | Produced$ C | SpellDescription$ Add {C}.");
            case 'U'->make(owner,"Name:Utility","ManaCost:no cost","Types:Land","A:AB$ Mana | Cost$ T | Produced$ C | SpellDescription$ Add {C}.");
            case 'B'->make(owner,"Name:Bauble","ManaCost:1","Types:Artifact");
            case 'K'->make(owner,"Name:Phantom","ManaCost:3","Types:Creature","PT:3/3",
                "T:Mode$ BecomesTarget | ValidTarget$ Card.Self | TriggerZones$ Battlefield | Execute$ TrigSac | TriggerDescription$ Sacrifice.",
                "SVar:TrigSac:DB$ Sacrifice","SVar:Targeting:Dies");
            default->throw new AssertionError(k);
        };
    }

    static Card source(Player p,int k){
        return switch(k){
            case 0->make(p,"Name:Icy","ManaCost:4","Types:Artifact",
                "A:AB$ Tap | Cost$ 1 T | ValidTgts$ Artifact,Creature,Land | SpellDescription$ Tap target artifact, creature, or land.");
            case 1->make(p,"Name:Frost","ManaCost:2 U","Types:Instant",
                "A:SP$ Tap | TargetMin$ 0 | TargetMax$ 2 | ValidTgts$ Creature | SpellDescription$ Tap up to two target creatures.");
            case 2->make(p,"Name:Point","ManaCost:1 W","Types:Instant",
                "A:SP$ Tap | ValidTgts$ Creature | SpellDescription$ Tap target creature.");
            case 3->make(p,"Name:Sleep","ManaCost:2 U U","Types:Sorcery",
                "A:SP$ TapAll | ValidTgts$ Player | ValidCards$ Creature | SpellDescription$ Tap all creatures target player controls.");
            case 4,5->make(p,"Name:Tapper","ManaCost:no cost","Types:Land",
                "A:AB$ Tap | Cost$ 1 T | ValidTgts$ Creature | SpellDescription$ Tap target creature.");
            case 6->make(p,"Name:Lock","ManaCost:2","Types:Artifact",
                "A:AB$ Tap | Cost$ 1 | Defined$ Self | SpellDescription$ Tap this artifact.");
            default->make(p,"Name:Freeze","ManaCost:X 1","Types:Instant",
                "A:SP$ Tap | Cost$ X 1 | TargetMin$ X | TargetMax$ X | ValidTgts$ Creature | SpellDescription$ Tap X target creatures.",
                "SVar:X:Count$xPaid");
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
        var windows=List.of(PhaseType.UPKEEP,PhaseType.COMBAT_BEGIN,PhaseType.COMBAT_DECLARE_ATTACKERS,
            PhaseType.MAIN1,PhaseType.COMBAT_BEGIN,PhaseType.MAIN2,PhaseType.END_OF_TURN);
        try(var out=new PrintWriter(args[1])){
            for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Tap"));
                game.setAge(GameStage.Play);
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                for(int k=0;k<8;k++)
                for(String theirs:List.of("-","2","4","T","R","U","B","12","24","T4","RU","2R","S","S1","4UB","124R","K","K4","2K"))
                for(String mine:List.of("-","2","S"))
                for(int w=0;w<windows.size();w++){
                    var opp=new ArrayList<Card>();
                    for(char c:theirs.toCharArray())if(c!='-'){var x=piece(q,c);x.setSickness(c=='S');opp.add(x);}
                    var own=new ArrayList<Card>();
                    for(char c:mine.toCharArray())if(c!='-'){var x=piece(p,c);x.setSickness(c=='S');own.add(x);}
                    for(int i=0;i<3;i++)own.add(LandReference.land(p,4));
                    var host=source(p,k);
                    boolean field=k==0||k>=4&&k<=6;
                    if(field){host.setSickness(false);own.add(host);}
                    if(k==4)own.add(make(p,"Name:Citadel","ManaCost:2 R","Types:Enchantment",
                        "T:Mode$ Phase | Phase$ End of Turn | TriggerZones$ Battlefield | Execute$ TrigDamage | TriggerDescription$ Damage.",
                        "SVar:TrigDamage:DB$ DealDamage | Defined$ TriggeredPlayer | NumDmg$ X",
                        "SVar:X:Count$Valid Land.untapped+ActivePlayerCtrl",
                        "S:Mode$ Continuous | Affected$ Land | AddSVar$ AITap",
                        "SVar:AITap:SVar:AITapDown:True"));
                    q.getZone(ZoneType.Battlefield).setCards(opp);
                    p.getZone(ZoneType.Battlefield).setCards(own);
                    p.getZone(ZoneType.Hand).setCards(field?List.of():List.of(host));
                    var all=new ArrayList<Card>(opp);
                    all.addAll(own);
                    game.getPhaseHandler().devModeSet(windows.get(w),w>=3&&w<=5?p:q,false,7);
                    game.getAction().checkStaticAbilities();
                    var sa=host.getSpellAbilities().stream().filter(a->a.getApi()!=null&&a.getApi().toString().startsWith("Tap")).findFirst().get();
                    sa.setActivatingPlayer(p);
                    for(int seed=0;seed<4;seed++){
                        sa.resetTargets();
                        MyRandom.setRandom(new Random(seed));
                        boolean play=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
                        var chosen=new StringBuilder();
                        if(play){
                            for(var t:sa.getTargets()){
                                if(chosen.length()>0)chosen.append(',');
                                if(t instanceof Player who)chosen.append(who==p?"P":"Q");
                                else chosen.append(all.indexOf((Card)t));
                            }
                        }
                        out.printf("%d %s %s %d %s %d %d %s%n",k,theirs,mine,w,mode,seed,play?1:0,chosen.length()==0?"-":chosen);
                    }
                }
            }
        }
    }
}
