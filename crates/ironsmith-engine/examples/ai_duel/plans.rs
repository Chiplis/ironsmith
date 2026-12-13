//! Local alternatives to the policy's joint combat declaration. The fixtures
//! have one attack target and no requirements involving multiple creatures.
use ironsmith::decision::{AttackerDeclaration as Attack, BlockerDeclaration as Block};
use ironsmith::decisions::context::{AttackersContext, BlockersContext};

const LIMIT: usize = 12;

fn add<T: PartialEq>(plans: &mut Vec<Vec<T>>, plan: Vec<T>) {
    if plans.len() < LIMIT && !plans.contains(&plan) {
        plans.push(plan);
    }
}

pub fn attacks(ctx: &AttackersContext, base: Vec<Attack>) -> Vec<Vec<Attack>> {
    let mut plans = vec![base];
    let eligible: Vec<_> = ctx
        .attacker_options
        .iter()
        .filter(|o| !o.valid_targets.is_empty())
        .collect();
    let declare = |include: &dyn Fn(&ironsmith::ObjectId) -> bool| {
        eligible
            .iter()
            .filter(|o| o.must_attack || include(&o.creature))
            .map(|o| Attack {
                creature: o.creature,
                target: o.valid_targets[0].clone(),
            })
            .collect()
    };
    add(&mut plans, declare(&|_| true));
    add(&mut plans, declare(&|_| false));
    for option in &eligible {
        if plans.len() == LIMIT {
            break;
        }
        let plan =
            declare(&|id| plans[0].iter().any(|a| a.creature == *id) ^ (*id == option.creature));
        add(&mut plans, plan);
    }
    plans
}

pub fn blocks(ctx: &BlockersContext, base: Vec<Block>) -> Vec<Vec<Block>> {
    let mut plans = vec![base];
    add(&mut plans, vec![]);
    for option in &ctx.blocker_options {
        if option.min_blockers > 1 {
            continue;
        }
        for replacement in
            std::iter::once(None).chain(option.valid_blockers.iter().map(|(id, _)| Some(*id)))
        {
            if plans.len() == LIMIT {
                return plans;
            }
            // Change one assignment, freeing the chosen blocker first.
            let mut plan = plans[0].clone();
            plan.retain(|b| b.blocking != option.attacker && Some(b.blocker) != replacement);
            if let Some(blocker) = replacement {
                plan.push(Block {
                    blocker,
                    blocking: option.attacker,
                });
            }
            plan.sort_by_key(|b| {
                ctx.blocker_options
                    .iter()
                    .position(|o| o.attacker == b.blocking)
            });
            add(&mut plans, plan);
        }
    }
    plans
}

#[cfg(test)]
mod tests {
    use super::*;
    use ironsmith::decisions::context::BlockerOptionContext;
    use ironsmith::{ObjectId, PlayerId};

    #[test]
    fn alternatives_reassign_blockers_without_using_one_twice() {
        let first = ObjectId::from_raw(1);
        let second = ObjectId::from_raw(2);
        let blocker = ObjectId::from_raw(3);
        let ctx = BlockersContext::new(
            PlayerId::from_index(1),
            [first, second]
                .map(|attacker| BlockerOptionContext {
                    attacker,
                    attacker_name: String::new(),
                    valid_blockers: vec![(blocker, String::new())],
                    min_blockers: 1,
                })
                .to_vec(),
        );
        let base = vec![Block {
            blocker,
            blocking: first,
        }];
        let plans = blocks(&ctx, base.clone());
        assert_eq!(
            plans,
            vec![
                base,
                vec![],
                vec![Block {
                    blocker,
                    blocking: second
                }]
            ]
        );
    }
}
