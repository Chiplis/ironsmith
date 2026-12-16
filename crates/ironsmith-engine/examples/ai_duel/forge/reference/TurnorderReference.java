// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.AiAttackController;
import forge.ai.AiProfileUtil;
import forge.game.*;
import forge.game.player.RegisteredPlayer;
import forge.util.*;
import java.io.PrintWriter;
import java.util.ArrayList;
import java.util.Random;

public class TurnorderReference extends Reference {
    public static void main(String[] args) throws Exception {
        Localizer.getInstance().initialize("en-US", args[0] + "/languages/");
        Lang.createInstance("en-US");
        AiProfileUtil.loadAllProfiles(args[0] + "/ai/");
        try (var out = new PrintWriter(args[1])) {
            for (int count : new int[]{2, 3, 4, 5}) {
                var entries = new ArrayList<RegisteredPlayer>();
                for (int i = 0; i < count; ++i) entries.add(registered("P" + i));
                var rules = new GameRules(GameType.Constructed);
                var game = new Game(entries, rules, new Match(rules, entries, "Multiplayer"));
                var players = game.getPlayers();
                game.reverseTurnOrder();
                for (int seat = 0; seat < count; ++seat) {
                    var actor = players.get(seat);
                    int next = (seat + 1) % count;
                    int last = (seat + count - 1) % count;
                    for (int life : new int[]{8, 9, 20}) {
                        players.get(next).setLife(life, null);
                        game.setMonarch(players.get(last));
                        game.setHasInitiative(players.get(next));
                        for (boolean combat : new boolean[]{false, true}) {
                            for (int seed : new int[]{1, 7, 33, 4096, 99173}) {
                                MyRandom.setRandom(new Random(seed));
                                var chosen = AiAttackController.choosePreferredDefenderPlayer(actor, combat);
                                out.printf("%d %d %d %d %d %d %d %d %d%n",
                                    count, seat, life, last, next, combat ? 1 : 0, seed, players.indexOf(chosen), MyRandom.getRandom().nextInt(100));
                            }
                        }
                    }
                }
            }
        }
    }
}

