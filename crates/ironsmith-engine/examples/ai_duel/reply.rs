//! One extra combat on the visible battlefield. Hands and land counts stay
//! fixed, marked damage clears, and the next attacker untaps. No hidden draws.
use crate::{
    GameState,
    duel::{self, Features},
    policy::Dense,
};

const ATTACK_LIMIT: usize = 12;
const BLOCK_LIMIT: usize = 32;

#[derive(Clone, Copy)]
struct Unit {
    power: i32,
    life: i32,
    tapped: bool,
}

struct Position {
    // Next attacker first, unlike the source snapshot.
    fixed: Features,
    units: [Vec<Unit>; 2],
}

impl Position {
    fn new(game: &GameState) -> Self {
        let original = duel::features(game);
        let mut fixed = [0.; 20];
        fixed[..3].copy_from_slice(&original[10..13]);
        fixed[10..13].copy_from_slice(&original[..3]);
        let mut units = [vec![], vec![]];
        for &id in &game.battlefield {
            let card = game.object(id).unwrap();
            if !card.is_creature() {
                continue;
            }
            let side = usize::from(game.controller_of(card) == game.turn.active_player);
            units[side].push(Unit {
                power: card.power().unwrap_or_default(),
                life: card.toughness().unwrap_or_default(),
                tapped: side == 1 && game.is_tapped(id),
            });
        }
        for team in &mut units {
            team.sort_by_key(|u| (-u.power, -u.life, u.tapped));
            // The reply search uses a u32 bit mask per side. Limit only
            // this heuristic, never the legal attack or block menu.
            team.truncate(31);
        }
        Self { fixed, units }
    }

    fn leaf(&self, attack: u32, dead: [u32; 2], damage: i32) -> Features {
        let mut row = self.fixed;
        row[10] -= damage as f32 / 20.;
        for side in 0..2 {
            let x = &mut row[side * 10..side * 10 + 10];
            for (i, u) in self.units[side].iter().enumerate() {
                if dead[side] & (1 << i) != 0 {
                    continue;
                }
                let (p, t) = (u.power as f32, u.life as f32);
                x[3] += 0.125;
                x[4] += p / 20.;
                x[5] += t / 20.;
                x[6] = x[6].max(p / 6.);
                x[7] = x[7].max(t / 6.);
                if !u.tapped && (side != 0 || attack & (1 << i) == 0) {
                    x[8] += 0.125;
                    x[9] += p / 20.;
                }
            }
        }
        row
    }
}

fn attacks(n: usize) -> Vec<u32> {
    let all = (1u32 << n) - 1;
    if all < ATTACK_LIMIT as u32 {
        return (0..=all).collect();
    }
    // Include a pass, all-in, strongest prefixes, and single holdbacks.
    let mut masks = vec![0, all];
    for i in 0..n {
        for mask in [(1 << (i + 1)) - 1, all ^ (1 << i)] {
            if !masks.contains(&mask) {
                masks.push(mask);
            }
            if masks.len() == ATTACK_LIMIT {
                return masks;
            }
        }
    }
    masks
}

#[derive(Clone, Copy, Default)]
struct Blocks {
    remaining: u32,
    used: u32,
    dead: [u32; 2],
    damage: i32,
}

struct Defense<'a, F> {
    position: &'a Position,
    attack: u32,
    score: &'a F,
    alpha: f32,
    worst: f32,
    leaves: usize,
}

impl<F: Fn(&Features) -> f32> Defense<'_, F> {
    // One blocker per attacker. Strongest threats first, with no-block
    // always evaluated separately even when the response budget is exhausted.
    fn visit(&mut self, mut line: Blocks) {
        if self.leaves >= BLOCK_LIMIT || self.worst <= self.alpha {
            return;
        }
        if line.remaining == 0 {
            self.leaves += 1;
            let row = self.position.leaf(self.attack, line.dead, line.damage);
            let score = if row[10] <= 0. {
                1.
            } else {
                (self.score)(&row)
            };
            self.worst = self.worst.min(score);
            return;
        }
        let index = line.remaining.trailing_zeros() as usize;
        line.remaining &= !(1 << index);
        let a = self.position.units[0][index];
        for (i, b) in self.position.units[1].iter().enumerate() {
            if b.tapped || line.used & (1 << i) != 0 {
                continue;
            }
            let mut next = line;
            next.used |= 1 << i;
            if b.power >= a.life {
                next.dead[0] |= 1 << index;
            }
            if a.power >= b.life {
                next.dead[1] |= 1 << i;
            }
            self.visit(next);
        }
        line.damage += a.power;
        self.visit(line);
    }
}

fn minimax(pos: &Position, score: impl Fn(&Features) -> f32) -> (f32, usize) {
    let mut best = 0f32;
    let mut leaves = 0;
    for attack in attacks(pos.units[0].len()) {
        let mut search = Defense {
            position: pos,
            attack,
            score: &score,
            alpha: best,
            worst: 1.,
            leaves: 0,
        };
        search.visit(Blocks {
            remaining: attack,
            ..Default::default()
        });
        if search.leaves == BLOCK_LIMIT && search.worst > best {
            // Include declining all blocks once even on large battlefields.
            let damage: i32 = pos.units[0]
                .iter()
                .enumerate()
                .filter(|(i, _)| attack & (1 << i) != 0)
                .map(|(_, u)| u.power)
                .sum();
            let row = pos.leaf(attack, [0; 2], damage);
            if row[10] > 0. {
                search.worst = search.worst.min(score(&row));
            }
            leaves += 1;
        }
        leaves += search.leaves;
        best = best.max(search.worst);
        if best >= 1. {
            break;
        }
    }
    (best, leaves)
}

/// Probability from the original active player's perspective.
pub fn forecast(game: &GameState, value: &Dense) -> (f32, usize) {
    let pos = Position::new(game);
    let (enemy, leaves) = minimax(&pos, |row| 1. / (1. + (-value.score(row)).exp()));
    (1. - enemy, leaves)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PlayerId, deck};
    use ironsmith::Zone;

    fn board() -> (GameState, ironsmith::ObjectId) {
        let cards = deck(true);
        let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
        game.players[0].life = 2;
        let [a, b] = [0, 1].map(PlayerId::from_index);
        let blocker = game.create_object_from_definition(&cards[21], a, Zone::Battlefield);
        let attacker = game.create_object_from_definition(&cards[17], b, Zone::Battlefield);
        game.tap(attacker);
        game.mark_damage(blocker, 1);
        (game, blocker)
    }

    #[test]
    fn token_armies_fit_the_reply_mask_without_shrinking_the_game() {
        let (mut g, _) = board();
        let token = &deck(true)[17];
        for _ in 0..40 {
            g.create_object_from_definition(token, PlayerId::from_index(1), Zone::Battlefield);
        }
        let pos = Position::new(&g);
        assert_eq!(pos.units[0].len(), 31);
        assert!(!attacks(pos.units[0].len()).is_empty());
        assert_eq!(g.battlefield.len(), 42);
    }
    #[test]
    fn next_combat_untaps_only_the_next_attacker_and_clears_damage() {
        let (mut game, blocker) = board();
        let pos = Position::new(&game);
        assert!(!pos.units[0][0].tapped);
        assert_eq!(pos.units[1][0].life, 2);
        assert_eq!(minimax(&pos, |_| 0.3).0, 0.3);
        game.tap(blocker);
        assert_eq!(minimax(&Position::new(&game), |_| 0.3).0, 1.);
        assert_eq!(game.damage_on(blocker), 1);
    }

    #[test]
    fn counterattack_finds_combined_lethal_and_cannot_reuse_a_blocker() {
        let (mut game, _) = board();
        game.create_object_from_definition(
            &deck(true)[17],
            PlayerId::from_index(1),
            Zone::Battlefield,
        );
        let pos = Position::new(&game);
        assert_eq!(minimax(&pos, |_| 0.4).0, 1.);
        let row = pos.leaf(1, [0, 0], 0);
        assert_eq!(row[0], 1.);
        assert_eq!(row[10], 0.1);
        assert_eq!(row[8], 0.125);
    }

    #[test]
    fn reply_is_bounded_and_hidden_identities_are_irrelevant() {
        let view = |hidden| {
            let (mut game, _) = board();
            let cards = deck(true);
            let b = PlayerId::from_index(1);
            game.create_object_from_definition(&cards[hidden], b, Zone::Hand);
            game.create_object_from_definition(&cards[hidden], b, Zone::Library);
            for _ in 0..8 {
                for p in [b, PlayerId::from_index(0)] {
                    game.create_object_from_definition(&cards[21], p, Zone::Battlefield);
                }
            }
            let (p, n) = minimax(&Position::new(&game), |x| {
                (x[4] - x[14] + x[0]).clamp(0., 1.)
            });
            assert!(n > 0 && n <= ATTACK_LIMIT * (BLOCK_LIMIT + 1));
            (p, n)
        };
        assert_eq!(view(0), view(39));
    }
}
