// Repeated instructions can have identical candidates, bounds and wording.
export function choiceStepKey(decision) {
  const step = decision?.choice_step;
  return step ? [step.current, step.total, step.text || ""] : [];
}

export function decisionKey(decision) {
  const metaKey = [
    decision.kind || "",
    decision.choice_kind || "",
    decision.player ?? "",
    decision.source_id ?? "",
    decision.source_name || "",
    decision.reason || "",
    decision.description || "",
    ...choiceStepKey(decision),
    decision.context_text || "",
    decision.consequence_text || "",
    decision.plan_id || "",
    decision.request_hash || "",
    decision.min_total ?? "",
    decision.max_total ?? "",
  ].join("|");
  if (decision.attacker_options) {
    return decision.attacker_options
      .map((opt) => {
        const targets = (opt.valid_targets || [])
          .map((target) => JSON.stringify(target))
          .join("+");
        return `${Number(opt.creature)}:${opt.must_attack ? 1 : 0}:${targets}`;
      })
      .join("|") + `|${metaKey}`;
  }
  if (decision.blocker_options) {
    return decision.blocker_options
      .map((opt) => {
        const blockers = (opt.valid_blockers || [])
          .map((blocker) => `${Number(blocker.id)}:${blocker.name || ""}`)
          .join("+");
        return `${Number(opt.attacker)}:${opt.min_blockers || 0}:${blockers}`;
      })
      .join("|") + `|${metaKey}`;
  }
  if (decision.candidates) {
    return decision.candidates.map((c) => c.id).join(",") + `|${metaKey}`
      + (decision.selection_alternatives?.length ? `|${JSON.stringify(decision.selection_alternatives)}` : "");
  }
  if (decision.options) {
    return decision.options
      .map((o) => {
        const related = Array.isArray(o.related_object_ids)
          ? o.related_object_ids.join("+")
          : "";
        return `${o.index}:${o.description}:${o.max_count ?? ""}:${o.legal ?? ""}:${related}`;
      })
      .join(",") + `|${metaKey}`;
  }
  if (decision.requirements) {
    return decision.requirements
      .map((r) =>
        (r.legal_targets || [])
          .map((t) => (t.kind === "player" ? `p${t.player}` : `o${t.object}`))
          .join("+")
      )
      .join(",") + `|${metaKey}`;
  }
  return `|${metaKey}`;
}
