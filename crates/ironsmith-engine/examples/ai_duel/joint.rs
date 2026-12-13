//! Public, fixture-specific estimates for a whole declaration. These never
//! advance or clone a game, read hidden cards, or run the value evaluator.
use crate::{
    Agent, GameState, PlayerId, duel,
    policy::{Dense, Model},
};
use ironsmith::ObjectId;
use ironsmith::decision::{AttackerDeclaration as Attack, BlockerDeclaration as Block};
use ironsmith::decisions::context::{BlockerOptionContext, BlockersContext};

pub const SCHEMA: &str = "ironsmith-combat-plan-v1";
pub const FEATURES: usize = 32;
pub type Row = [f32; FEATURES];

pub fn rank(net: &Dense, rows: &[Row]) -> usize {
    let mut best = (0, f32::NEG_INFINITY);
    for (i, row) in rows.iter().enumerate() {
        let score = net.score(row);
        if score > best.1 {
            best = (i, score);
        }
    }
    best.0
}

pub fn attack(
    lists: &crate::interaction::Lists,
    game: &GameState,
    model: &Model,
    plan: &[Attack],
    base: bool,
) -> Row {
    let attackers: Vec<_> = plan.iter().map(|a| a.creature).collect();
    let defender = PlayerId::from_index(1 - game.turn.active_player.index() as u8);
    let blockers: Vec<_> = game
        .battlefield
        .iter()
        .copied()
        .filter(|&id| {
            let obj = game.object(id).unwrap();
            obj.is_creature() && game.controller_of(obj) == defender && !game.is_tapped(id)
        })
        .map(|id| (id, String::new()))
        .collect();
    // The frozen per-creature policy predicts one response for each attack.
    // Never consult the rival's network or recursively run the plan ranker.
    let ctx = BlockersContext::new(
        defender,
        attackers
            .iter()
            .map(|&attacker| BlockerOptionContext {
                attacker,
                attacker_name: String::new(),
                valid_blockers: blockers.clone(),
                min_blockers: 1,
            })
            .collect(),
    );
    let mut predictor = Agent::predictor(model, lists);
    let blocks: Vec<_> = predictor
        .assign_blocks(game, &ctx, None, attackers.len())
        .into_iter()
        .map(|b| Block {
            blocker: b.blocker,
            blocking: b.blocking,
        })
        .collect();
    encode(game, &attackers, &blocks, false, base)
}

pub fn block(game: &GameState, ctx: &BlockersContext, plan: &[Block], base: bool) -> Row {
    let attackers: Vec<_> = ctx.blocker_options.iter().map(|o| o.attacker).collect();
    encode(game, &attackers, plan, true, base)
}

fn encode(
    game: &GameState,
    attackers: &[ObjectId],
    blocks: &[Block],
    defending: bool,
    base: bool,
) -> Row {
    let stats = |id| {
        let obj = game.object(id).unwrap();
        (
            obj.power().unwrap_or_default(),
            obj.toughness().unwrap_or_default() - game.damage_on(id) as i32,
        )
    };
    let mut damage = 0;
    let mut dead = vec![];
    let mut lost_power = [0; 2];
    let mut committed = 0;
    for &id in attackers {
        let (power, life) = stats(id);
        committed += power;
        if let Some(b) = blocks.iter().find(|b| b.blocking == id) {
            let (p, t) = stats(b.blocker);
            if power >= t {
                dead.push(b.blocker);
                lost_power[1] += p;
            }
            if p >= life {
                dead.push(id);
                lost_power[0] += power;
            }
        } else {
            damage += power;
        }
    }
    let mut post = duel::projected_features(game, &dead, attackers);
    let life = game.players[1 - game.turn.active_player.index()].life;
    post[10] = (life - damage) as f32 / 20.;
    let mut row = [0.; FEATURES];
    // Present the acting side first. The same head scores either role.
    let me = defending as usize;
    let foe = me ^ 1;
    row[..10].copy_from_slice(&post[me * 10..me * 10 + 10]);
    row[10..20].copy_from_slice(&post[foe * 10..foe * 10 + 10]);
    row[20] = me as f32;
    row[21] = base as u8 as f32;
    row[22] = attackers.len() as f32 / 8.;
    row[23] = blocks.len() as f32 / 8.;
    row[24] = committed as f32 / 20.;
    row[25] = damage as f32 / 20.;
    row[26] = lost_power[me] as f32 / 20.;
    row[27] = lost_power[foe] as f32 / 20.;
    row[28] = (damage >= life && !defending) as u8 as f32;
    row[29] = (damage >= life && defending) as u8 as f32;
    row[30] = post[14] - post[0]; // surviving defending power vs attacker life
    row[31] = post[13] - post[8]; // possible counterattack vs untapped creatures
    row
}

#[cfg(test)]
mod tests {
    use super::*;
    use ironsmith::Zone;

    #[test]
    fn whole_attack_accounts_for_trades_and_reserves_without_mutation() {
        let cards = crate::deck(true);
        let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
        let [a, b] = [0, 1].map(PlayerId::from_index);
        game.players[1].life = 3;
        let [small, large, reserve] = [17, 25, 33]
            .map(|i| game.create_object_from_definition(&cards[i], a, Zone::Battlefield));
        let blocker = game.create_object_from_definition(&cards[21], b, Zone::Battlefield);
        let before = duel::features(&game);
        let attackers = [small, large];
        let trade = [Block {
            blocker,
            blocking: small,
        }];
        let attack = encode(&game, &attackers, &trade, false, false);
        // 2/1 trades with 2/2, 3/1 hits the player and 4/2 stays home.
        assert_eq!((attack[3], attack[8], attack[9]), (0.25, 0.125, 0.2));
        assert_eq!((attack[10], attack[13], attack[28]), (0., 0., 1.));
        assert_eq!((attack[26], attack[27]), (0.1, 0.1));
        assert_eq!(encode(&game, &[small], &trade, false, false)[28], 0.);
        assert_eq!(
            encode(
                &game,
                &[large],
                &[Block {
                    blocker,
                    blocking: large
                }],
                false,
                false
            )[28],
            0.
        );
        assert_eq!(duel::features(&game), before);
        assert!(!game.is_tapped(reserve));
        let defense = encode(&game, &attackers, &trade, true, false);
        assert_eq!(&attack[0..10], &defense[10..20]);
        assert_eq!(defense[29], 1.);
        let save = encode(
            &game,
            &attackers,
            &[Block {
                blocker,
                blocking: large,
            }],
            true,
            false,
        );
        assert_eq!(save[29], 0.);
        assert_eq!(save[0], 0.05);
    }

    #[test]
    fn estimates_ignore_hidden_identities_and_respect_marked_damage() {
        let cards = crate::deck(true);
        let observe = |hidden| {
            let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
            let [a, b] = [0, 1].map(PlayerId::from_index);
            let attacker = game.create_object_from_definition(&cards[17], a, Zone::Battlefield);
            let blocker = game.create_object_from_definition(&cards[29], b, Zone::Battlefield);
            game.create_object_from_definition(&cards[hidden], b, Zone::Hand);
            game.create_object_from_definition(&cards[hidden], b, Zone::Library);
            let blocks = [Block {
                blocker,
                blocking: attacker,
            }];
            let live = encode(&game, &[attacker], &blocks, true, false);
            assert_eq!(live[3], 0.125);
            game.mark_damage(blocker, 1);
            let row = encode(&game, &[attacker], &blocks, true, false);
            assert_eq!(row[3], 0.);
            row
        };
        assert_eq!(observe(0), observe(39));
    }
}
