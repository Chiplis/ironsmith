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

public class MergeReference extends Reference {
    static Card unit(Player controller,int code,String[] keys){
        int key=(code/6)%keys.length;
        var card=TrickReference.creature(controller,code%6+1,keys[key]);
        if(key==9)card.addStaticAbility("Mode$ CantBlockBy | ValidAttacker$ Creature.Self | Description$ CARDNAME can't be blocked.");
        return card;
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
        try(var out=new PrintWriter(args[1])){

            var rng=new Random(36);
            var host=new PaperCard(CardRules.fromScript(List.of("Name:Host","ManaCost:4","Types:Creature",
                "PT:3/4","K:Mutate:2","Oracle:Mutate {2}")),"TST",CardRarity.Common);
            String[] keys={"","Flying","First Strike","Deathtouch","Vigilance","Double Strike",
                "Trample","Lifelink","Defender","","CARDNAME can't block."};
            for(int i=0;i<512;i++){
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Merge"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,6);
                var source=Card.fromPaperCard(host,p);
                p.getZone(ZoneType.Hand).setCards(List.of(source));
                var choices=new ArrayList<Card>();
                var codes=new ArrayList<String>();
                for(int j=0;j<1+i%7;j++){
                    int code=rng.nextInt(4*6*keys.length);
                    var card=unit(p,code,keys);
                    choices.add(card);
                    codes.add(Integer.toString(code));
                }
                var foes=new ArrayList<Card>();
                for(int j=0;j<i%4;j++){
                    int code=rng.nextInt(6*keys.length);
                    foes.add(unit(q,code,keys));
                    codes.add(Integer.toString(code));
                }
                p.getZone(ZoneType.Battlefield).setCards(choices);
                q.getZone(ZoneType.Battlefield).setCards(foes);
                for(int j=0;j<choices.size();j++){
                    int state=Integer.parseInt(codes.get(j))/(6*keys.length);
                    choices.get(j).setSickness((state&1)!=0);
                    choices.get(j).setTapped((state&2)!=0);
                }
                var mutate=source.getSpellAbilities().stream().filter(s->s.isMutate()).findFirst().get();
                mutate.setActivatingPlayer(p);
                var ai=SpellApiToAi.Converter.get(mutate);
                boolean play=ai.canPlayWithSubs(p,mutate).willingToPlay();
                int target=play?choices.indexOf(mutate.getTargets().getFirstTargetedCard()):-1;
                var card=choices.get(Math.max(0,target));
                var top=ai.chooseSingleEntity(p,mutate,List.of(source,card),false,p,Map.of());
                var encode=forge.game.ability.AbilityFactory.getAbility("DB$ Encode | SpellDescription$ Encode.",source);
                encode.setActivatingPlayer(p);
                var recipient=SpellApiToAi.Converter.get(encode).chooseSingleEntity(p,encode,choices,false,p,Map.of());
                var haunt=forge.game.ability.AbilityFactory.getAbility("DB$ Haunt | ValidTgts$ Creature | SpellDescription$ Haunt.",source);
                haunt.setActivatingPlayer(p);
                var all=new ArrayList<Card>(choices);
                all.addAll(foes);
                if(!SpellApiToAi.Converter.get(haunt).doTriggerNoCostWithSubs(p,haunt,true).willingToPlay())throw new AssertionError();
                out.printf("%d %d %d %d %d %s%n",target,top==source?0:1,choices.indexOf(recipient),
                    all.indexOf(haunt.getTargets().getFirstTargetedCard()),choices.size(),String.join(" ",codes));
            }
        }
    }
}
