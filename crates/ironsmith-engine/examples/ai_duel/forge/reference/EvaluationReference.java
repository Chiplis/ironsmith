// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.ai.simulation.GameStateEvaluator;
import forge.game.*;
import forge.game.phase.PhaseType;
import forge.game.zone.ZoneType;
import forge.util.*;
import java.io.PrintWriter;
import java.util.List;

public class EvaluationReference extends Reference {
    public static void main(String[] args) throws Exception {
        Localizer.getInstance().initialize("en-US", args[0] + "/languages/");
        Lang.createInstance("en-US");
        AiProfileUtil.loadAllProfiles(args[0] + "/ai/");
        var evaluator = new GameStateEvaluator();
        try (var out = new PrintWriter(args[1])) {
            for (int count : new int[]{2, 3}) {
                var entries = new java.util.ArrayList<forge.game.player.RegisteredPlayer>();
                for (int i = 0; i < count; ++i) entries.add(registered("P" + i));
                var rules = new GameRules(GameType.Constructed);
                var game = new Game(entries, rules, new Match(rules, entries, "Evaluation"));
                var players = game.getPlayers();
                var ai = players.get(0);
                // The active player has no creatures so these comparisons
                // isolate the scoring function from the combat simulation.
                for (int phase : new int[]{1, 2}) {
                    game.getPhaseHandler().devModeSet(phase == 1 ? PhaseType.MAIN1 : PhaseType.MAIN2,
                                                     players.get(1), false, 5);
                    for (int hand : new int[]{0, 1, 7, 8, 12}) {
                        ai.getZone(ZoneType.Hand).setCards(SpellReference.cards(ai, hand));
                        for (int life : new int[]{3, 10, 20}) {
                            ai.setLife(life, null);
                            for (int who = 1; who < count; ++who) {
                                var enemy = players.get(who);
                                enemy.setLife(21 - 4 * who, null);
                                enemy.getZone(ZoneType.Hand).setCards(SpellReference.cards(enemy, who * 2));
                            }
                            for (int size : new int[]{0, 1, 4}) {
                                var c = fixture(ai, false, size, size, "");
                                c.setSickness(true);
                                ai.getZone(ZoneType.Battlefield).setCards(size == 0 ? List.of() : List.of(c));
                                var score = evaluator.getScoreForGameState(game, ai);
                                out.printf("%d %d %d %d %d %d %d%n", count, phase, hand, life, size, score.value, score.summonSickValue);
                            }
                        }
                    }
                }
            }
        }
    }
}
