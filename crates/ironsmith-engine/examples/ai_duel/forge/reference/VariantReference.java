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

public class VariantReference extends Reference {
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

            String[] names={"Tree of Redemption","Tree of Perdition","Evra, Halcyon Witness","Homeward Path"};
            String[] abilities={
                "ExchangeLifeVariant | Cost$ T | Defined$ You | Mode$ Toughness",
                "ExchangeLifeVariant | Cost$ T | ValidTgts$ Opponent | Mode$ Toughness",
                "ExchangeLifeVariant | Cost$ 4 | Defined$ You | Mode$ Power",
                "GainControlVariant | Cost$ T | AllValid$ Creature | ChangeController$ CardOwner | AILogic$ GainControlOwns"
            };
            for(String setting:List.of("Default","Cautious","Reckless","Experimental")){
                profile=setting;
                for(int mode=0;mode<4;mode++){
                    if(mode!=2&&!setting.equals("Default"))continue;
                    for(int power:new int[]{2,4,6,9,13})for(int keyword=0;keyword<2;keyword++){
                        if(mode!=2&&mode!=1&&keyword!=0||mode==3&&power!=2)continue;
                        var entries=List.of(registered("A"),registered("B"),registered("C"));
                        var rules=new GameRules(GameType.Constructed);
                        var game=new Game(entries,rules,new Match(rules,entries,"Exchange"));
                        var players=game.getPlayers();
                        var p=players.get(0);
                        var q=players.get(1);
                        var r=players.get(2);
                        var ph=game.getPhaseHandler();
                        ph.devModeSet(PhaseType.MAIN1,p,false,7);
                        var lines=new ArrayList<>(List.of("Name:"+names[mode],"ManaCost:4",
                            mode==3?"Types:Land":"Types:Creature","Oracle:Exchange.",
                            "A:AB$ "+abilities[mode]+" | SpellDescription$ Exchange."));
                        if(mode!=3)lines.add("PT:"+power+"/"+power);
                        if(mode==2&&keyword==1)lines.add("K:Lifelink");
                        var source=Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),p);
                        var api=mode==3?forge.game.ability.ApiType.GainControlVariant:forge.game.ability.ApiType.ExchangeLifeVariant;
                        var sa=source.getSpellAbilities().stream().filter(a->a.getApi()==api).findFirst().orElseThrow();
                        sa.setActivatingPlayer(p);
                        var enemy=TrickReference.creature(q,5,"");
                        q.getZone(ZoneType.Battlefield).setCards(List.of(enemy));
                        p.getZone(ZoneType.Battlefield).setCards(List.of(source));
                        if(mode==1&&keyword==1){
                            var remedy=Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of(
                                "Name:Tainted Remedy","ManaCost:2 B","Types:Enchantment","Oracle:Replace life gain.")),
                                "TST",CardRarity.Common),p);
                            p.getZone(ZoneType.Battlefield).setCards(List.of(source,remedy));
                        }
                        source.setSickness(false);
                        enemy.setSickness(false);
                        for(int stage=0;stage<8;stage++){
                            Player turn=stage==1||stage==5||stage==6?q:stage==2?r:p;
                            var phase=stage<3?PhaseType.MAIN1:stage==7?PhaseType.MAIN2:PhaseType.COMBAT_DECLARE_BLOCKERS;
                            ph.devModeSet(phase,turn,false,7);
                            if(mode==3){
                                for(int i=0;i<3;i++){
                                    Player owner=players.get(i);
                                    Player controller=players.get((i+1)%3);
                                    var list=new ArrayList<Card>();
                                    if(controller==p)list.add(source);
                                    if((stage&(1<<i))!=0){
                                        var card=TrickReference.creature(owner,3,"");
                                        card.setController(controller,3);
                                        list.add(card);
                                    }
                                    controller.getZone(ZoneType.Battlefield).setCards(list);
                                }
                            }else if(phase==PhaseType.COMBAT_DECLARE_BLOCKERS){
                                var combat=new Combat(turn);
                                ph.setCombat(combat);
                                combat.addAttacker(turn==p?source:enemy,turn==p?q:p);
                                combat.setBlocked(turn==p?source:enemy,stage==4||stage==6);
                                if(stage==4||stage==6)combat.addBlocker(turn==p?source:enemy,turn==p?enemy:source);
                            }else ph.setCombat(null);
                            for(int a:new int[]{2,5,8,14,20})for(int b:new int[]{2,7,12,18})for(int c:new int[]{3,15}){
                                if(mode==3&&(a!=2||b!=2||c!=3)||mode!=1&&c!=3)continue;
                                p.setLife(a,null);q.setLife(b,null);r.setLife(c,null);
                                sa.resetTargets();
                                MyRandom.setRandom(new Random(a+b));
                                boolean play=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
                                out.printf("%s %d %d %d %d %d %d %d %d %d%n",setting,mode,power,keyword,stage,a,b,c,
                                    play?(mode==1?players.indexOf(sa.getTargets().getFirstTargetedPlayer()):0):-1,
                                    MyRandom.getRandom().nextInt(100));
                            }
                        }
                    }
                }
            }
        }
    }
}
