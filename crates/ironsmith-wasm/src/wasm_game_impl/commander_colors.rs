use super::*;
use ironsmith::decisions::context::{SelectOptionsContext, SelectableOption};
use ironsmith::static_abilities::PregameActionKind;
use ironsmith::types::Subtype;

impl WasmGame {
    // Before choices are made, validate that there are enough available
    // choices for the deck. Hidden reveals later use the actual identity.
    pub(super) fn initial_commander_allowance(
        definitions: &[CardDefinition],
    ) -> ironsmith_core::CommanderDeckAllowance {
        let mut allowance = Self::commander_deck_allowance(definitions);
        for definition in definitions {
            if definition.abilities.iter().any(|ability| matches!(
                &ability.kind,
                ironsmith::AbilityKind::Static(ability)
                    if matches!(ability.pregame_action_kind(), Some(PregameActionKind::ChooseColor))
            )) {
                let colors = allowance.extra_identity_colors.get_or_insert_with(Default::default);
                colors.count += 1;
                colors.classes.push(Default::default());
            }
        }
        allowance
    }

    pub(super) fn commander_color_queue(&self, order: &[PlayerId]) -> Vec<(PlayerId, ObjectId)> {
        let mut queue = Vec::new();
        for &player in order {
            for &id in &self.game.command_zone {
                let Some(card) = self.game.object(id) else {
                    continue;
                };
                if card.owner == player && self.game.is_commander(id)
                    && self.game.chosen_color(id).is_none()
                    && card.abilities.iter().any(|ability| matches!(
                        &ability.kind,
                        ironsmith::AbilityKind::Static(ability)
                            if matches!(ability.pregame_action_kind(), Some(PregameActionKind::ChooseColor))
                    ))
                {
                    queue.push((player, id));
                }
            }
        }
        queue
    }

    // With two commanders, either may supply a missing color. Only constrain
    // the current choice when every remaining choice is needed by the deck.
    fn pending_commander_color(&self) -> Option<(PlayerId, ObjectId, Vec<Color>)> {
        let queue = &self.pregame.as_ref()?.commander_color_choices;
        let &(owner, id) = queue.first()?;
        let remaining = queue.iter().filter(|(seat, _)| *seat == owner).count();
        let identity = self.game.get_commander_color_identity(owner);
        let mut deck = ColorSet::COLORLESS;
        for &card in &self.game.player(owner)?.library {
            let Some(object) = self.game.object(card) else {
                continue;
            };
            deck = deck.union(self.game.object_color_identity(object));
            for (subtype, color) in [
                (Subtype::Plains, Color::White),
                (Subtype::Island, Color::Blue),
                (Subtype::Swamp, Color::Black),
                (Subtype::Mountain, Color::Red),
                (Subtype::Forest, Color::Green),
            ] {
                if object.subtypes.contains(&subtype) {
                    deck = deck.with(color);
                }
            }
        }
        let mut options: Vec<_> = Color::ALL
            .into_iter()
            .filter(|&color| deck.contains(color) && !identity.contains(color))
            .collect();
        if options.len() < remaining {
            options = Color::ALL.to_vec();
        }
        Some((owner, id, options))
    }

    pub(super) fn commander_color_prompt(&self) -> Option<DecisionContext> {
        let (owner, id, colors) = self.pending_commander_color()?;
        let options = colors
            .into_iter()
            .enumerate()
            .map(|(index, color)| SelectableOption::new(index, color.name()))
            .collect();
        Some(DecisionContext::SelectOptions(SelectOptionsContext::new(
            owner,
            Some(id),
            "Choose a color for your commander",
            options,
            1,
            1,
        )))
    }

    pub(super) fn apply_commander_color(
        &mut self,
        answer: ReplayDecisionAnswer,
    ) -> Result<(), JsValue> {
        let Some((owner, id, colors)) = self.pending_commander_color() else {
            return Err(runtime_execution_error("no commander color choice pending"));
        };
        let ReplayDecisionAnswer::Options(indices) = answer else {
            return Err(runtime_execution_error("expected a commander color"));
        };
        let [index] = indices.as_slice() else {
            return Err(runtime_execution_error(
                "choose exactly one commander color",
            ));
        };
        let color = colors
            .get(*index)
            .ok_or_else(|| runtime_execution_error("invalid commander color"))?;
        let stable = self.game.object(id).unwrap().stable_id.object_id();
        self.game.set_chosen_color(id, *color);
        self.game.record_commander_color_identity(owner, stable, id);
        self.pregame
            .as_mut()
            .unwrap()
            .commander_color_choices
            .remove(0);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phase_rules_commander_color_before_draw_follows_card() {
        with_fixture_stack(check_commander_color);
    }

    fn check_commander_color() {
        let _guard = crate::test_id_counter_guard();
        let mut wasm = WasmGame::new_with_registry(CardRegistry::new());
        wasm.game = GameState::new(vec!["Alice".into(), "Bob".into()], 40);
        let alice = PlayerId::from_index(0);
        let piper = ironsmith_registry_test::compile_to_runtime_definition(
            "The Prismatic Piper",
            "Mana cost: {5}\nType: Legendary Creature — Shapeshifter\nPower/Toughness: 3/3\nIf The Prismatic Piper is your commander, choose a color before the game begins. The Prismatic Piper is the chosen color.\nPartner (You can have two commanders if both have partner.)",
            false,
        ).unwrap();
        let island = ironsmith_registry_test::compile_to_runtime_definition(
            "Island",
            "Type: Basic Land — Island",
            false,
        )
        .unwrap();
        let allowance = WasmGame::initial_commander_allowance(std::slice::from_ref(&piper));
        assert_eq!(allowance.extra_identity_colors.unwrap().count, 1);
        let id = wasm
            .game
            .create_object_from_definition(&piper, alice, Zone::Command);
        wasm.game.set_as_commander(id, alice);
        wasm.game
            .create_object_from_definition(&island, alice, Zone::Library);
        wasm.game
            .create_object_from_definition(&island, PlayerId::from_index(1), Zone::Library);
        wasm.finish_match_setup(1).unwrap();
        assert!(wasm.game.player(alice).unwrap().hand.is_empty());
        let Some(DecisionContext::SelectOptions(prompt)) = wasm.build_pregame_decision().unwrap()
        else {
            panic!("expected color choice")
        };
        assert_eq!(prompt.options.len(), 1);
        assert_eq!(prompt.options[0].description, "blue");
        assert!(
            wasm.apply_commander_color(ReplayDecisionAnswer::Options(vec![1]))
                .is_err()
        );
        assert_eq!(wasm.game.chosen_color(id), None);
        wasm.apply_commander_color(ReplayDecisionAnswer::Options(vec![0]))
            .unwrap();
        wasm.normalize_pregame_state().unwrap();
        assert_eq!(wasm.game.player(alice).unwrap().hand.len(), 1);
        assert_eq!(
            wasm.game.get_commander_color_identity(alice),
            ColorSet::BLUE
        );
        let moved = wasm
            .game
            .move_object_by_effect(id, Zone::Battlefield)
            .unwrap();
        wasm.game.refresh_continuous_state().unwrap();
        assert_eq!(wasm.game.current_colors(moved), Some(ColorSet::BLUE));
        assert_eq!(
            wasm.game
                .object_color_identity(wasm.game.object(moved).unwrap()),
            ColorSet::BLUE
        );
    }
}
