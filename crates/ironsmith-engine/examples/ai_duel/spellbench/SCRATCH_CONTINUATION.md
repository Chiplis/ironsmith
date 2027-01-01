# Continuing toward 60%

The target is at least 60% wins against the native IronSmith UI AI on balanced, previously unused deals with controllers swapped. A qualifying development result triggers a separate 1,024-game confirmation on new seeds. Report the point estimate, paired interval and sample size. Never select training actions using UI predictions. Evaluation-only comparisons with this opponent use the v115 settings documented in SCRATCH.md.

## Branches and reproduction

Use the repository and environment in SCRATCH.md. Keep the original W, P and PY definitions. All results use local native execution. Historical folders contain checkpoint snapshots, some from older script versions. To reproduce, work in a new folder on the same filesystem. Existing output folders are never reused for new experiments. A PAUSE file in a training folder stops after the current collection and update. Check the actual latest.pt and history.json on resume. The new numbered continuation runs need all earlier numbered snapshots. The matched10 schedule ends at 12,000 and must stay in its original directory.

The base of this phase is the 12k matched control. The control20 directory uses a copy of the optimized Cargo release executable, the matched10 immutable input files and numbered snapshots, and its 12000.pt copied as latest.pt. It omits assigned-roles.json to resume ordinary population sampling. Restore the original 12k training code from control20/scratch.py when reproducing the old batch order. Until 20k, the minibatch sorter mistakenly used a fixed tuple length. From 25k training onward it reads the token dimension. This changed update ordering as well as padding. The 20k to 25k comparison also introduces a source-specific residual and cannot isolate the effect of the batching fix.

Run the following with fresh destination paths. For each train call add --device mps --workers 7 on the original machine. Use --device cpu to test on a CPU. The standard PPO command pauses at each configured milestone.

```sh
"$PY" -B "$P/scratch_pairs.py" "$W/matched10" "$W/pairs01" --rounds 32
"$PY" -B "$P/scratch_effect.py" "$W/matched10" "$W/pairs01" "$W/effect01"
"$PY" -B "$P/scratch_hands.py" "$W/matched10" "$W/hand-check.json"
"$PY" -B "$P/scratch_keep.py" "$W" "$W/keep01" --limit 17000
"$PY" -B "$P/scratch_combine.py" "$W" "$W/control20" "$W/joint20" --n 20000
"$PY" -B "$P/scratch_affinity.py" "$W/control20" "$W/affinity25"
"$PY" -B "$P/scratch.py" train "$W/affinity25" --limit 25000 --device mps --workers 7
"$PY" -B "$P/scratch_continue.py" "$W/affinity25" "$W/slow30" --n 25000 --scale 0.5
"$PY" -B "$P/scratch.py" train "$W/slow30" --limit 30000 --device mps --workers 7
"$PY" -B "$P/scratch_continue.py" "$W/slow30" "$W/slow40" --n 30000
"$PY" -B "$P/scratch.py" train "$W/slow40" --limit 40000 --device mps --workers 7
"$PY" -B "$P/scratch_pairs.py" "$W/affinity25" "$W/casts25" --casts --base 1320000000 --checkpoint 25000 --workers 6 --rounds 32
"$PY" -B "$P/scratch_timing.py" "$W/slow30" "$W/casts25" "$W/timing30" --n 30000
"$PY" -B "$P/scratch_blend.py" "$W/timing30" "$W/effect01" "$W/blend30"
"$PY" -B "$P/scratch_screen.py" "$W/blend30" --opponent ui --count 256 --workers 6
"$PY" -B "$P/scratch.py" eval "$W/slow30" --checkpoint 30000 --opponent ui --count 256 --workers 7
"$PY" -B "$P/compare_transformer.py" "$W/slow30/dev/30000-ui-256/raw.jsonl" "$W/blend30/dev/effect-ui-256/raw.jsonl"
```

## Evidence boundaries

Combat and timing use independent seed families and replay a sampled subset of reachable positions from full games, including crowded boards. Replays verify the actor, encoded observation digest and legality index at the selected decision. Each alternative uses the same hidden deal for a clean paired difference. The model itself receives only policy-visible observations. Each replay switches one action and resumes normal greedy self-play, so the measured effect depends on the subsequent policy. No perfect-information search is used in play. These comparisons cannot establish an optimal action for every possible hidden deal.

Combat learns two regularized conditional preference models using visible stats, keyword relations and terminal outcomes. It does not use an expert label or a separate combat reward. Timing estimates the effect of casting a legal instant at observed passes. Both fit on decisive outcomes and exclude every fifth collection batch from fitting. The timing model ranks only alternatives to an intended pass. Other spell choices still use the transformer. Labels in the recorded files refer to terminal outcomes. The paired datasets contain more than one decision from some deals, so raw counts are descriptive. The separate native benchmark estimates whole-game strength.

The first-mulligan model uses only the acting seat's opening seven reconstructed offline from past training records after 128 native hand checks. It controls for matchup and training stage during fitting. Inference reads only own card identities and land counts. It is observational and may have selection bias. It was tested separately. The timing and combat combination retains the underlying transformer's own opening policy.

The evaluation-only effect.pt snapshots retain the parent history but omit optimizer state. Train from the nearest numbered ancestor. The per-source target model and lower-rate variants are trainable. Always check optimizer_rates in the branch config and the optimizer groups in latest.pt for actual rates after a scale change.
