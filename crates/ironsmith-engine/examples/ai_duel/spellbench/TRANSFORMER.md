# Local duel transformer

[duel_transformer.py](duel_transformer.py) pretrains the policy on pilot decisions.
[live_transformer.py](live_transformer.py) runs that model inside native duels.
The browser's Play vs AI opponent remains unchanged.

## M3 benchmark

Apple M3, eight CPU cores, 24 GB unified memory, PyTorch 2.10.0. All runs used
the same 11,394 training positions and 2,713 validation positions. The validation
split holds out whole games (seed divisible by five), with the same eight deck
lists as training. The model saw no validation games during optimization.
Checkpoint selection used validation loss, so this is not an independent test.

| Device | Batch | Epoch 1 | Epoch 2 | Positions/s over first two epochs |
| --- | ---: | ---: | ---: | ---: |
| CPU, four threads | 64 | 19.55 s | 20.11 s | 575 |
| M3 GPU, FP32 | 64 | 12.68 s | 10.67 s | 976 |

Epochs three and four on the GPU took 10.84 and 10.67 seconds.
All four epochs together averaged 1,016 training positions/s. Training,
validation and writing the best checkpoint took 49.3 seconds after loading.
The trainer synchronizes Metal before and after the timed loop. Data is on
the device before the loop. Collection, packing and initial loading are separate.

Short tests after warmup at batch 64 used 16 full optimizer steps. Padding
everything to 64 tokens reached 574 positions/s on the GPU. Grouping by
length reached 1,163 in FP32 and 884 with float16 autocast. The grouped
microbenchmark sampled shorter positions than the full epoch. Use full
epoch times for planning. The measured rate is for fitting, not inference
or engine simulation.

The second GPU epoch achieved 79.4% agreement with the teacher and
81.7% accuracy predicting the winner from the acting player's perspective,
weighted by decision. These metrics say nothing directly about head-to-head
win rate. The validation value loss increased from 0.430 to 0.619 by epoch
four. The selected checkpoint was reloaded on CPU and reproduced both
accuracies. The 256-game collection took 14.5 seconds including compilation,
serialization and reading back the records. More games are needed to test
generalization.

## Model and examples

The [Rust recorder](../cantrip/transformer_record.rs) is enabled only on
request. It collected 14,180 positions from 15,632 observed menus.
Missing state features and unresolved card references can prevent recording.
The packer excluded 73 positions that could not fit the complete observation
and legal menu. It packed 14,107 positions averaging 27.4 tokens each.
Omitted positions are a potential source of bias toward simpler boards.

The 4,985,607-parameter network has six pre-normalized attention blocks,
eight heads, width 256 and feed-forward width 1,024. Inputs include an
actor-relative summary, turn and phase, own hand, battlefield, stack,
face-up exile, graveyards, legal actions and up to four previous recorded
actions by that player. Unknown cards have a reserved embedding. The model
uses local card references, not engine IDs. The policy softmax is masked
to legal actions. The remaining heads predict a win and whether the opponent
holds each of five card types. Hidden hand labels are never inputs.
Training minimizes teacher cross-entropy plus outcome binary cross-entropy
plus 0.25 times mean hand-label binary cross-entropy. AdamW uses learning
rate 0.0002 and global gradient clipping at 1. This initial stage uses supervised learning on pilot trajectories.

## Reproduce

Use the release build in [BELIEF.md](BELIEF.md) including the new recorder.
Start in the repository root with PyTorch and NumPy installed. Use a fresh
directory for each collection. The source only needs creatures.json and
pilot.json from the existing prepare command.

```sh
P=crates/ironsmith-engine/examples/ai_duel/spellbench
W=target/m3-transformer-new
python3 -B "$P/belief.py" "$W/source" prepare
python3 -B "$P/duel_transformer.py" "$W" collect --source "$W/source" --rounds 4
python3 -B "$P/duel_transformer.py" "$W" pack
python3 -B "$P/duel_transformer.py" "$W" bench --device cpu --batches 32 64 --compare
python3 -B "$P/duel_transformer.py" "$W" bench --device mps --compare
python3 -B "$P/duel_transformer.py" "$W" bench --device mps --compare --amp
python3 -B "$P/duel_transformer.py" "$W" train --device mps --epochs 4 --name m3
python3 -B "$P/duel_transformer.py" "$W" train --device cpu --epochs 2 --name cpu
python3 -B "$P/duel_transformer.py" "$W" evaluate --name m3
(cd "$P" && python3 -B -m unittest test_duel_transformer test_belief test_self_play)
```

Metal must be available to the Python process. The packer and trainer keep
the dataset in memory, so larger runs will require sharding. Checkpoints
contain model weights and vocabularies for evaluation, without optimizer state.


## Live self-play and evaluation

Run from the repository root on a Unix host with PyTorch and NumPy. Use the
release build from BELIEF.md. The commands below expect the prepared pool
in target/belief and a pretrained m3.pt in target/m3-transformer. To create
those from scratch, use the preparation and pretraining steps above with
W=target/m3-transformer and use target/belief in place of "$W/source".

```sh
P=crates/ironsmith-engine/examples/ai_duel/spellbench
python3 -Bu "$P/live_transformer.py" target/live-100k --games 100000
python3 -Bu "$P/live_transformer.py" target/live-100k --arena
(cd "$P" && python3 -B -m unittest test_live_transformer)
```

The default device is MPS. Use --device cpu for a CPU run. Each game opens
a private local Unix socket. The server batches pending menus across games
and maintains separate histories for the two players. Each seat uses the
transformer on its first encodable multi-option menu each turn. The native
direct pilot with Basilisk scoring handles the rest, including menus that
would exceed 64 tokens. The pilot still handles London mulligans. The model
samples in self-play and takes the highest-probability legal action in the
arena. The actor receives visible inputs only. The engine adds pilot actions
and opposing hand labels to the training trace after the action is chosen.

A generation schedules up to 1,024 games on 48 workers. Only decisive games
with a model action by each player count. Replacement deals use fresh seeds.
One pass of AdamW at 1e-5 follows each generation. The clipped policy objective
uses terminal win minus the frozen actor's win estimate and a probability
ratio clipped to [0.8, 1.2]. The auxiliary losses weight pilot imitation by
0.12, win prediction by 0.4 and opposing hand prediction by 0.1.
The next generation plays with the updated model. Repeating the training
command resumes latest.pt, including the optimizer and next seed. The game
count is a cumulative target. Use a separate output directory per experiment.

Training starts at seed 720000000. Evaluation starts at 730000000 and
uses the same eight decks with fresh shuffles. One round covers every
ordered matchup including mirrors. Each deal runs twice with controllers
swapped. The opposing controller uses the UI's v115 pilot, tuned confirmation,
opening policy, reader, value weights and card values. See arena.jsonl for
individual games and arena.json for a 95% bootstrap interval resampling
complete deals. The estimate applies to these decks only.

## Mixed training with uncapped decisions

The second experiment starts from the saved 39,933-game checkpoint and
resets the optimizer, training count and seed range. The native actor now
scores every multi-option menu sent through the decision adapter, plus
London redraws and bottom choices. That includes repeated decisions
within a turn and the adapter's sequential combat, target and mode choices.
The pilot supplies an imitation label. The native agent still handles
prompts outside this adapter (including automatic payment, ordering and
distribution) and retains loop guards and validation of joint declarations.
This is a native experiment. It does not replace the browser opponent.

The 64-token encoder prioritizes action references and drops excess context
cards before dropping any action. References without a visible card use index
zero. A menu over 63 actions stops the run. The UI side uses the same search
settings as evaluation. Training records only transformer actions, verifies
the expected actor seats for each game and replaces nondecisive games.
Each 256-game batch normally has 128 self-play games and 128 UI games with
alternating UI seats. The final batch corrects the totals to 5,000 of each.
The UI wins metric in the log (wins_vs_ui) counts wins **by the transformer**
using sampled moves. Arena games use greedy moves and separate seeds.

```sh
P=crates/ironsmith-engine/examples/ai_duel/spellbench
mkdir -p target/mixed-before
cp target/live-100k/latest.pt target/mixed-before/latest.pt
python3 -Bu "$P/live_transformer.py" target/mixed-before --mixed --arena --device cpu --arena-first 770000000
python3 -Bu "$P/live_transformer.py" target/mixed-10k --mixed --start target/live-100k/latest.pt \
  --workers 12 --generation 256 --games 10000 --first 760000000
python3 -Bu "$P/live_transformer.py" target/mixed-10k --mixed --arena --device cpu --arena-first 770000000
python3 -B "$P/compare_transformer.py" target/mixed-before/arena.jsonl target/mixed-10k/arena.jsonl
```
