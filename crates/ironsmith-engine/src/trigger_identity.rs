use std::hash::{Hash, Hasher};

/// Hash a `Debug` representation directly into a hasher without allocating.
pub(crate) fn hash_debug(
    hasher: &mut impl Hasher,
    value: &impl std::fmt::Debug,
) -> std::fmt::Result {
    struct DebugHasher<'a, H> {
        hasher: &'a mut H,
    }

    impl<H: Hasher> std::fmt::Write for DebugHasher<'_, H> {
        fn write_str(&mut self, s: &str) -> std::fmt::Result {
            self.hasher.write(s.as_bytes());
            Ok(())
        }
    }

    let mut sink = DebugHasher { hasher };
    std::fmt::write(&mut sink, format_args!("{value:?}"))
}

/// Fingerprint canonical payloads and the typed native vocabulary without
/// rendering an executor. Legacy native wrappers retain ordered child programs.
pub(crate) fn hash_effect(state: &mut impl Hasher, effect: &crate::Effect) {
    use crate::effects::{MayEffect, SequenceEffect, TaggedEffect, WithIdEffect};
    effect.0.effect_kind().hash(state);
    if let Some(model) = effect.serialized_model() {
        model.hash(state);
        return;
    }
    if crate::effects::cards::hash_scalar(effect, state) {
        return;
    }
    if let Some(initiative) = effect.downcast_ref::<crate::effects::TakeInitiativeEffect>() {
        // The designation is the same source for all attacking controllers,
        // but each controller who connected gets a separate transfer.
        initiative.player.hash(state);
    } else if let Some(wrapper) = effect.downcast_ref::<TaggedEffect>() {
        (&wrapper.tag, wrapper.outcome_only, &wrapper.action).hash(state);
    } else if let Some(wrapper) = effect.downcast_ref::<WithIdEffect>() {
        wrapper.id.hash(state);
    } else if let Some(sequence) = effect.downcast_ref::<SequenceEffect>() {
        (sequence.surface, &sequence.result_label).hash(state);
    } else if let Some(optional) = effect.downcast_ref::<MayEffect>() {
        (
            &optional.payment_receipt,
            &optional.decider,
            std::mem::discriminant(&optional.fallback),
            optional.pay_as_cost,
        )
            .hash(state);
    } else {
        effect.0.as_ref().type_id().hash(state);
        effect.0.get_target_spec().hash(state);
    }
    let mut count = 0usize;
    effect.visit_child_effects(&mut |child| {
        count += 1;
        hash_effect(state, child);
    });
    count.hash(state);
}

pub(crate) fn hash_cost(state: &mut impl Hasher, cost: &crate::cost::TotalCost) {
    let program = cost.clone().try_map(|component| {
        component
            .compiled_model()
            .cloned()
            .ok_or(())?
            .try_map_effect(|effect| {
                let mut h = std::collections::hash_map::DefaultHasher::new();
                hash_effect(&mut h, &effect);
                Ok::<_, ()>(h.finish())
            })
    });
    program.hash(state);
}

/// Hash the actual spending predicates and on-spend programs. The produced
/// symbol is supplied separately by the caller.
pub(crate) fn restrictions_key(restrictions: &[crate::ability::ManaUsageRestriction]) -> u64 {
    let mut state = std::collections::hash_map::DefaultHasher::new();
    restrictions.len().hash(&mut state);
    for restriction in restrictions {
        let Ok(typed) = restriction.clone().try_map_effects(&mut |effect| {
            let mut inner = std::collections::hash_map::DefaultHasher::new();
            hash_effect(&mut inner, &effect);
            Ok::<_, std::convert::Infallible>(inner.finish())
        });
        typed.hash(&mut state);
    }
    state.finish()
}
