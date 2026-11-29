pub type ResolutionProgram = ironsmith_core::ResolutionProgram<crate::effect::Effect>;
pub type ResolutionSegment = ironsmith_core::ResolutionSegment<crate::effect::Effect>;
pub type SelfReplacementBranch = ironsmith_core::SelfReplacementBranch<crate::effect::Effect>;

/// Tags whose cast instruction copies the printed definition named by the
/// tagged card ("a copy of the card with the noted name").
pub(crate) fn named_copy_cast_tags(program: &ResolutionProgram) -> Vec<crate::tag::TagKey> {
    fn visit(effect: &crate::effect::Effect, out: &mut Vec<crate::tag::TagKey>) {
        if let Some(cast) = effect.downcast_ref::<crate::effects::CastTaggedEffect>()
            && cast.copy_named_definition
            && !out.contains(&cast.tag)
        {
            out.push(cast.tag.clone());
        }
        effect.visit_child_effects(&mut |child| visit(child, out));
    }
    let mut out = Vec::new();
    for effect in program.all_effects() {
        visit(effect, &mut out);
    }
    out
}
