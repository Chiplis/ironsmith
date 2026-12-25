//! Apply the same side preference before committing mana and when the
//! engine asks for a target. Only intervene on creature-only menus.
use super::*;
use ironsmith::{Zone, game_state::Target};

fn creature(g: &GameState, target: Target) -> Option<ObjectId> {
    let Target::Object(id) = target else {
        return None;
    };
    (g.battlefield.contains(&id) && !g.is_face_down(id) && g.object(id)?.is_creature())
        .then_some(id)
}

pub(super) fn choose(g: &GameState, m: &Menu, pick: usize) -> usize {
    match m.items[pick] {
        Item::Target(target) => {
            let Some(source) = m.source.and_then(|id| g.object(id)) else {
                return pick;
            };
            // An Aura already on the field may be targeting something
            // with an unrelated triggered or activated ability.
            if !matches!(source.zone, Zone::Stack | Zone::Hand)
                || source.aura_attach_filter.is_none()
            {
                return pick;
            }
            let Some(id) = creature(g, target) else {
                return pick;
            };
            let friendly = crate::forge::friendly_aura(source);
            let preferred = |id| (g.current_controller(id) == Some(m.actor)) == friendly;
            if preferred(id) {
                return pick;
            }
            let mut best = None;
            for (i, item) in m.items.iter().enumerate() {
                let Item::Target(t) = *item else { return pick };
                let Some(x) = creature(g, t) else { return pick };
                if preferred(x) {
                    let score = 2 * i64::from(g.calculated_power(x).unwrap_or(0))
                        + i64::from(g.calculated_toughness(x).unwrap_or(0));
                    best = best.max(Some((score, i)));
                }
            }
            best.map_or(pick, |(_, i)| i)
        }
        Item::Cast(id) if g.players[m.actor.index()].hand.contains(&id) => {
            let Some(o) = g.object(id) else { return pick };
            let Some(aura) = &o.aura_attach_filter else {
                return pick;
            };
            let legal = ironsmith::game_loop::compute_legal_targets(
                g,
                &aura.target_spec(),
                m.actor,
                Some(id),
            );
            let friendly = crate::forge::friendly_aura(o);
            if legal.is_empty()
                || !legal.iter().all(|&t| {
                    creature(g, t)
                        .is_some_and(|x| (g.current_controller(x) == Some(m.actor)) != friendly)
                })
            {
                return pick;
            }
            let develop = |item: &Item| {
                matches!(item, Item::Cast(x) if g.players[m.actor.index()].hand.contains(x)
                    && g.object(*x).is_some_and(|o| o.is_creature()))
            };
            m.items
                .iter()
                .position(|item| land(*item))
                .or_else(|| m.items.iter().position(develop))
                .or_else(|| m.items.iter().position(|item| *item == Item::Pass))
                .unwrap_or(pick)
        }
        _ => pick,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::finishers::tests::compile;

    #[test]
    fn creature_auras_respect_controller_and_available_targets() {
        let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
        let [us, them] = [0, 1].map(PlayerId::from_index);
        let unit = crate::curriculum::creature("Scout", (2, 2)).build();
        let foe = game.create_object_from_definition(&unit, them, Zone::Battlefield);
        let buff = compile(
            "Blessing",
            "Mana cost: {W}\nType: Enchantment — Aura\nEnchant creature\nEnchanted creature gets +2/+2.",
        );
        let buff = game.create_object_from_definition(&buff, us, Zone::Hand);
        let mut menu = Menu {
            actor: us,
            source: None,
            stack_card: None,
            base: 0,
            view: 0,
            items: vec![Item::Cast(buff), Item::Pass],
        };
        assert_eq!(choose(&game, &menu, 0), 1);
        let ally = game.create_object_from_definition(&unit, us, Zone::Battlefield);
        assert_eq!(choose(&game, &menu, 0), 0);
        menu.items = vec![
            Item::Target(Target::Object(foe)),
            Item::Target(Target::Object(ally)),
        ];
        menu.source = Some(buff);
        assert_eq!(choose(&game, &menu, 0), 1);
        assert_eq!(choose(&game, &menu, 1), 1);
        for text in [
            "Enchanted creature gets -2/-2.",
            "Enchanted creature can't attack or block.",
        ] {
            let curse = compile(
                "Curse",
                &format!("Mana cost: {{B}}\nType: Enchantment — Aura\nEnchant creature\n{text}"),
            );
            menu.source = Some(game.create_object_from_definition(&curse, us, Zone::Stack));
            assert_eq!(choose(&game, &menu, 1), 0, "{text}");
        }
        menu.items.pop();
        menu.source = Some(buff);
        assert_eq!(choose(&game, &menu, 0), 0);
    }
}
