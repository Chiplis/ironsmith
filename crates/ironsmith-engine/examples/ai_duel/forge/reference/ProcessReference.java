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

public class ProcessReference extends Reference {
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

            profile="Default";
            CardType.Constant.BASIC_TYPES.add("Swamp");
            CardType.Constant.ARTIFACT_TYPES.add("Equipment");
            String[] rulesText={
                "SP$ RepeatEach | Cost$ 2 | RepeatPlayers$ Player | RepeatSubAbility$ Drain | AILogic$ AllPlayerLoseLife",
                "AB$ RepeatEach | Cost$ T | RepeatPlayers$ Player | RepeatSubAbility$ Drain | AILogic$ AllPlayerLoseLife",
                "SP$ RepeatEach | Cost$ 2 | RepeatCards$ Creature.token | RepeatSubAbility$ Clone | AILogic$ CloneAllTokens",
                "AB$ RepeatEach | Cost$ 1 W | RepeatCards$ Equipment.YouCtrl | RepeatSubAbility$ Equip | AILogic$ EquipAll",
                "SP$ RepeatEach | Cost$ 2 | RepeatPlayers$ Player | RepeatSubAbility$ Balance | AILogic$ BalanceLands",
                "AB$ RepeatEach | Cost$ Exile<1/CARDNAME> | RepeatPlayers$ Opponent | RepeatSubAbility$ Grave | AILogic$ Never"
            };
            var entries=List.of(registered("A"),registered("B"),registered("C"));
            var rules=new GameRules(GameType.Constructed);
            var game=new Game(entries,rules,new Match(rules,entries,"Process"));
            game.setAge(GameStage.Play);
            var players=game.getPlayers();
            var p=players.get(0);
            for(int k=0;k<rulesText.length;k++){
                var card=Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of(
                    "Name:Process","ManaCost:2","Types:"+(k==1||k==3||k==5?"Creature":"Sorcery"),"PT:2/2",
                    "A:"+rulesText[k]+" | SpellDescription$ Process.",
                    "SVar:Drain:DB$ LoseLife | Defined$ Player.IsRemembered | LifeAmount$ X",
                    "SVar:X:Count$Valid "+(k==0?"Creature":"Swamp")+".RememberedPlayerCtrl",
                    "SVar:Clone:DB$ CopyPermanent | Defined$ Remembered | Controller$ RememberedController",
                    "SVar:Equip:DB$ Attach | Defined$ Remembered | Target$ Self",
                    "SVar:Grave:DB$ ChooseCard | Defined$ Remembered | Amount$ 2 | ChoiceZone$ Graveyard",
                    "SVar:Balance:DB$ Sacrifice | Defined$ Remembered | SacValid$ Land",
                    "Oracle:Process.")),"TST",CardRarity.Common),p);
                var sa=card.getSpellAbilities().stream().filter(a->a.getApi()==forge.game.ability.ApiType.RepeatEach).findFirst().orElseThrow();sa.setActivatingPlayer(p);
                for(int ours=0;ours<=6;ours++)for(int theirs=0;theirs<=5;theirs++)for(int last:new int[]{0,1,4}){
                    for(int seat=0;seat<3;seat++){
                        var q=players.get(seat);
                        var field=new ArrayList<Card>();
                        if(q==p&&(k==1||k==3||k==5))field.add(card);
                        int count=seat==0?ours:seat==1?theirs:last;
                        for(int i=0;i<count;i++){
                            Card unit=fixture(q,k==1||k==4,1,1,"");
                            if(k==1)unit.setType(CardType.parse("Basic Land Swamp",false));
                            if(k==2){
                                if(i==1&&last==1)unit.setType(CardType.parse("Artifact",false));
                                unit.setGamePieceType(GamePieceType.TOKEN);
                            }
                            if(k==3)unit=EquipReference.equipment(q);
                            field.add(unit);
                        }
                        q.getZone(k==5 && seat!=0?ZoneType.Graveyard:ZoneType.Battlefield).setCards(field);
                        if(seat==0)card.setSickness(false);
                        if(k==3&&seat==0&&ours>0&&last!=0)field.get(1).attachToEntity(card,sa,true);
                    }
                    for(int phase=0;phase<3;phase++){
                        game.getPhaseHandler().devModeSet(phase==1?PhaseType.MAIN2:PhaseType.MAIN1,
                            phase==2?players.get(1):p,false,6);
                        for(int life:new int[]{5,7,20}){
                            p.setLife(life,null);
                            MyRandom.setRandom(new Random(7));
                            boolean cast=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
                            out.printf("%d %d %d %d %d %d %d %d%n",k,ours,theirs,last,phase,life,cast?1:0,MyRandom.getRandom().nextInt(100));
                        }
                    }
                }
            }
        }
    }
}
