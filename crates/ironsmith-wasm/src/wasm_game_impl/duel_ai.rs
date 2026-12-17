// Local-only. The model sees both original decklists, never an ordered library
// reconstructed from the current hand. Keep one agent for the whole game so
// that targeting and payment retries can refer to an earlier choice.
#[wasm_bindgen]
impl WasmGame {
    #[wasm_bindgen(js_name = enableDuelAi)]
    pub fn enable_duel_ai(&mut self, seat: u8, difficulty: Option<String>) -> Result<(), JsValue> {
        if seat > 1
            || self.game.players.len() != 2
            || self.loaded_decks.len() != 2
            || self.perspective.0 == seat
            || self.loaded_decks.iter().any(Vec::is_empty)
        {
            return Err(JsValue::from_str(
                "The AI needs a local duel with two loaded decks and a human perspective",
            ));
        }
        let mut decks = [Vec::new(), Vec::new()];
        for (index, deck) in decks.iter_mut().enumerate() {
            for name in &self.loaded_decks[index] {
                deck.push(
                    self.find_card_definition(name)
                        .ok_or_else(|| {
                            JsValue::from_str(&format!("Missing definition for {name}"))
                        })?
                        .clone(),
                );
            }
            for &id in &self.game.players[index].commanders {
                let obj = self.game.object(id).ok_or("Missing commander")?;
                deck.push(
                    self.find_card_definition(&obj.name)
                        .ok_or("Missing commander definition")?
                        .clone(),
                );
            }
        }
        let opponent = ironsmith_duel_ai::Opponent::with_difficulty(
            [&decks[0], &decks[1]],
            difficulty
                .as_deref()
                .unwrap_or(ironsmith_duel_ai::Opponent::DEFAULT_DIFFICULTY),
        )
        .map_err(|e| JsValue::from_str(&e))?;
        self.duel_ai = Some((seat, Box::new(opponent)));
        self.cached_snapshot = None;
        Ok(())
    }

    /// Hand the AI seat back to local control mid-game.
    #[wasm_bindgen(js_name = disableDuelAi)]
    pub fn disable_duel_ai(&mut self) {
        self.duel_ai = None;
        self.cached_snapshot = None;
    }

    /// Aggregate diagnostics only. No cards or sampled states cross the bridge.
    #[wasm_bindgen(js_name = duelAiSearchCounts)]
    pub fn duel_ai_search_counts(&self) -> Vec<u32> {
        self.duel_ai
            .as_ref()
            .map_or([0; 3], |(_, ai)| ai.search_counts())
            .to_vec()
    }

    /// Suggestions go back through normal dispatch so the worker journal
    /// records actual game commands and never needs to reproduce inference.
    #[wasm_bindgen(js_name = getDuelAiCommand)]
    pub fn get_duel_ai_command(&mut self) -> Result<JsValue, JsValue> {
        let seat = self.duel_ai.as_ref().ok_or("No local AI")?.0;
        if self.pending_decision.as_ref().map(|c| c.player().0) != Some(seat)
            || self.perspective.0 == seat
        {
            return Err(JsValue::from_str("Not the AI's decision"));
        }
        // Automated snapshots can be pass-only. Complete the same bounded
        // legality proofs as the UI, ignoring speculative display candidates.
        if self.priority_analysis_pending() && self.begin_priority_analysis("duel-ai".into()) {
            for _ in 0..512 {
                let step = self
                    .advance_priority_analysis_step("duel-ai", 64)
                    .map_err(|e| JsValue::from_str(&e.to_string()))?;
                if step.is_none_or(|s| s.finished) {
                    break;
                }
            }
            self.cancel_priority_analysis();
        }
        let game = self.pending_decision_game.as_deref().unwrap_or(&self.game);
        let ctx = self.pending_decision.as_ref().ok_or("Missing decision")?;
        let counters = snapshot_id_counters();
        let ai = &mut self.duel_ai.as_mut().unwrap().1;
        let result = ai
            .prepare_search(
                game,
                self.runner.as_ref(),
                &self.trigger_queue,
                &self.priority_state,
                ctx,
            )
            .and_then(|()| duel_ai_command(ai, game, self.runner.as_ref(), ctx));
        restore_id_counters(counters);
        let command = result.map_err(|e| JsValue::from_str(&e))?;
        serde_wasm_bindgen::to_value(&command).map_err(|e| JsValue::from_str(&e.to_string()))
    }
}

fn duel_ai_command(
    ai: &mut ironsmith_duel_ai::Opponent,
    game: &GameState,
    runner: Option<&ironsmith::TurnRunner>,
    ctx: &DecisionContext,
) -> Result<UiCommand, String> {
    use ironsmith::mana_payment::ManaPaymentResponse;
    use ironsmith::{
        decision::DecisionMaker,
        decisions::{DecisionSpec, context::PriorityContext},
    };
    let agent = ai.begin(game)?;
    let options = |option_indices| UiCommand::SelectOptions { option_indices };
    let objects = |ids: Vec<ObjectId>| UiCommand::SelectObjects {
        object_ids: ids.into_iter().map(|id| id.0).collect(),
        object_stable_ids: vec![],
        object_hidden_refs: vec![],
    };
    let command = match ctx {
        DecisionContext::Priority(c) => {
            let proven;
            let menu = if let Some(actions) = &c.payment_proven_actions {
                proven = PriorityContext::new(game, c.player, actions.clone())
                    .map_err(|e| e.to_string())?;
                &proven
            } else {
                c
            };
            let action = agent.decide_priority(game, menu);
            UiCommand::PriorityAction {
                action_index: None,
                action_ref: Some(priority_action_ref_for_game(game, &action)),
            }
        }
        DecisionContext::ManaPayment(c) => {
            let response = match agent.decide_mana_payment(game, c) {
                ManaPaymentResponse::Confirm {
                    plan_id,
                    request_hash,
                } => ManaPaymentCommand::Confirm {
                    plan_id: plan_id.to_string(),
                    request_hash: request_hash.to_string(),
                },
                ManaPaymentResponse::Replan { preferences } => mana_payment_replan_command(preferences),
                ManaPaymentResponse::Activate { source, ability_index } => ManaPaymentCommand::Activate {
                    source_id: source.0.to_string(),
                    ability_index,
                },
                ManaPaymentResponse::Cancel => ManaPaymentCommand::Cancel,
            };
            UiCommand::ManaPayment { response }
        }
        DecisionContext::Boolean(c) => options(vec![usize::from(agent.decide_boolean(game, c))]),
        DecisionContext::Number(c) => UiCommand::NumberChoice {
            value: agent.decide_number(game, c),
        },
        DecisionContext::TextInput(c) => UiCommand::TextChoice {
            value: agent.decide_text(game, c),
        },
        DecisionContext::SelectObjects(c) => objects(agent.decide_objects(game, c)),
        DecisionContext::Partition(c) => objects(agent.decide_partition(game, c)),
        DecisionContext::SelectOptions(c) => options(agent.decide_options(game, c)),
        DecisionContext::Modes(c) => {
            let DecisionContext::SelectOptions(menu) =
                c.spec.build_context(c.player, c.source, game)
            else {
                return Err("Missing mode menu".into());
            };
            options(agent.decide_options(game, &menu))
        }
        DecisionContext::HybridChoice(c) => options(vec![
            c.options
                .iter()
                .min_by_key(|o| matches!(o.symbol, ironsmith::mana::ManaSymbol::Life(_)))
                .ok_or("Missing hybrid choice")?
                .index,
        ]),
        DecisionContext::Order(c) => options(
            agent
                .decide_order(game, c)
                .iter()
                .filter_map(|id| c.items.iter().position(|(item, _)| item == id))
                .collect(),
        ),
        DecisionContext::Colors(c) => {
            let colors = colors_for_context(c);
            options(
                agent
                    .decide_colors(game, c)
                    .iter()
                    .take(if c.same_color { 1 } else { c.count as usize })
                    .filter_map(|color| colors.iter().position(|item| item == color))
                    .collect(),
            )
        }
        DecisionContext::Counters(c) => UiCommand::SelectCounters {
            allocations: agent
                .decide_counters(game, c)
                .into_iter()
                .filter_map(|(ty, count)| {
                    let index = c
                        .available_counters
                        .iter()
                        .position(|(kind, _)| *kind == ty)?;
                    Some(CounterAllocation { index, count })
                })
                .collect(),
        },
        DecisionContext::Distribute(c) => {
            let split = runner
                .and_then(|r| ironsmith_duel_ai::combat_damage(game, r, c))
                .unwrap_or_else(|| agent.decide_distribute(game, c));
            let mut indices = vec![];
            for (target, count) in split {
                let i = c
                    .targets
                    .iter()
                    .position(|t| t.target == target)
                    .ok_or("Missing distribution target")?;
                indices.extend(std::iter::repeat_n(i, count as usize));
            }
            options(indices)
        }
        DecisionContext::Proliferate(c) => {
            let result = agent.decide_proliferate(game, c);
            let permanents = c.eligible_permanents.iter().enumerate()
                .filter_map(|(i, (id, _))| result.permanents.contains(id).then_some(i));
            let players = c.eligible_players.iter().enumerate()
                .filter_map(|(i, (p, _))| result.players.contains(p).then_some(c.eligible_permanents.len() + i));
            options(permanents.chain(players).collect())
        }
        DecisionContext::Targets(c) => UiCommand::SelectTargets {
            targets: agent
                .decide_targets(game, c)
                .into_iter()
                .map(|t| match t {
                    Target::Player(p) => TargetInput::Player { player: p.0 },
                    Target::Object(o) => TargetInput::Object { object: o.0 },
                })
                .collect(),
        },
        DecisionContext::Attackers(c) => UiCommand::DeclareAttackers {
            declarations: ai
                .attackers(game, runner.ok_or("Missing combat")?, c)?
                .into_iter()
                .filter_map(|a| {
                    Some(AttackerDeclarationInput {
                        creature: a.creature.0,
                        target: match a.target {
                            AttackTarget::Player(p) => AttackTargetInput::Player { player: p.0 },
                            AttackTarget::Planeswalker(o) => {
                                AttackTargetInput::Planeswalker { object: o.0 }
                            }
                            AttackTarget::Battle(o) => AttackTargetInput::Battle { object: o.0 },
                            AttackTarget::Nothing { .. } => return None,
                        },
                    })
                })
                .collect(),
            bands: vec![],
        },
        DecisionContext::Blockers(c) => UiCommand::DeclareBlockers {
            declarations: ai
                .blockers(game, runner.ok_or("Missing combat")?, c)?
                .into_iter()
                .map(|b| BlockerDeclarationInput {
                    blocker: b.blocker.0,
                    blocking: b.blocking.0,
                })
                .collect(),
        },
    };
    ai.ready()?;
    Ok(command)
}
