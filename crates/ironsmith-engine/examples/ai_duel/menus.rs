//! Engine-independent snapshots of live legal combat menus. Only relative
//! battlefield indices cross the boundary, never object IDs or hidden cards.
use crate::{GameState, PlayerId};
use ironsmith::ObjectId;
use ironsmith::decision::{AttackerDeclaration, BlockerDeclaration};
use ironsmith::decisions::context::{AttackersContext, BlockersContext};
use serde_json::{Value, json};

pub const SCHEMA: &str = "ironsmith-combat-menus-v1";

fn snapshot(
    game: &GameState,
    player: PlayerId,
    build: impl FnOnce(&dyn Fn(ObjectId) -> usize) -> Value,
) -> Value {
    let card = |id: ObjectId, field: bool| {
        let obj = game.object(id).unwrap();
        let kind = if obj.is_land() {
            4
        } else if obj.is_creature() {
            1
        } else {
            6
        };
        json!([
            kind,
            obj.mana_cost.as_ref().map_or(0, |m| m.mana_value()),
            obj.power(),
            obj.toughness(),
            field && game.is_tapped(id),
            field && obj.is_creature() && game.is_summoning_sick(id),
            if field { game.damage_on(id) } else { 0 }
        ])
    };
    let players:Vec<_>=game.players.iter().map(|p|{
        let mut hand=Vec::new();
        if p.id==player{
            hand=p.hand.iter().map(|&id|card(id,false)).collect();
            hand.sort_by_cached_key(Value::to_string);
        }
        let grave:Vec<_>=p.graveyard.iter().map(|&id|card(id,false)).collect();
        json!({"life":p.life,"library":p.library.len(),"hand":p.hand.len(),"lands":p.lands_played_this_turn,"visible":hand,"grave":grave})
    }).collect();
    let mut field: Vec<_> = game
        .battlefield
        .iter()
        .map(|&id| {
            let seat = game.controller_of(game.object(id).unwrap()).index();
            (id, json!([seat, card(id, true)]))
        })
        .collect();
    field.sort_by_cached_key(|x| x.1.to_string());
    let menu = build(&|id| {
        field
            .iter()
            .position(|x| x.0 == id)
            .expect("battlefield permanent")
    });
    let field: Vec<_> = field.into_iter().map(|x| x.1).collect();
    json!({"turn":game.turn.turn_number,"players":players,"field":field,"menu":menu})
}

pub fn attacks(
    game: &GameState,
    ctx: &AttackersContext,
    plans: &[Vec<AttackerDeclaration>],
) -> Value {
    snapshot(game, ctx.player, |index| {
        let mut eligible: Vec<_> = ctx
            .attacker_options
            .iter()
            .filter(|o| !o.valid_targets.is_empty())
            .map(|o| index(o.creature))
            .collect();
        eligible.sort_unstable();
        let choices: Vec<Vec<_>> = plans
            .iter()
            .map(|p| p.iter().map(|a| index(a.creature)).collect())
            .collect();
        json!({"eligible":eligible,"plans":choices})
    })
}

pub fn blocks(game: &GameState, ctx: &BlockersContext, plans: &[Vec<BlockerDeclaration>]) -> Value {
    snapshot(game, ctx.player, |index| {
        let mut attackers = vec![];
        let mut allowed = vec![];
        for o in &ctx.blocker_options {
            let a = index(o.attacker);
            attackers.push(a);
            allowed.extend(o.valid_blockers.iter().map(|(b, _)| [index(*b), a]));
        }
        allowed.sort_unstable();
        attackers.sort_unstable();
        let choices: Vec<Vec<_>> = plans
            .iter()
            .map(|p| {
                p.iter()
                    .map(|b| [index(b.blocker), index(b.blocking)])
                    .collect()
            })
            .collect();
        json!({"attackers":attackers,"allowed":allowed,"plans":choices})
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Zone, deck};

    #[test]
    fn export_keeps_hidden_cards_out_and_resolves_indices_after_sorting() {
        let cards = deck(true);
        let [me, other] = [0, 1].map(PlayerId::from_index);
        let make = |hidden| {
            let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
            game.create_object_from_definition(&cards[hidden], other, Zone::Hand);
            game.create_object_from_definition(&cards[hidden], other, Zone::Library);
            game.create_object_from_definition(&cards[21], me, Zone::Hand);
            game.create_object_from_definition(&cards[0], other, Zone::Battlefield);
            let attacker = game.create_object_from_definition(&cards[17], me, Zone::Battlefield);
            snapshot(&game, me, |index| json!(index(attacker)))
        };
        let position = make(0);
        assert_eq!(position, make(39));
        assert_eq!(position["players"][1]["visible"], json!([]));
        assert_eq!(position["players"][1]["hand"], 1);
        assert_eq!(position["players"][1]["library"], 1);
        let index = position["menu"].as_u64().unwrap() as usize;
        assert_eq!(position["field"][index][1][2], 2);
        assert_eq!(position["field"][index][1][3], 1);
    }
}
