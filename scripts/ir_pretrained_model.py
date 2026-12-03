#!/usr/bin/env python3
"""Comparison model: a pretrained code LLM fine-tuned on the same task as ir_neural_model.py.

Same inputs (abstracted card text plus retrieved precedent) and the same IR output tokens. The
base model stays frozen: low-rank adapters are trained on its layers, and the IR vocabulary gets
its own small embedding table that also serves as the output layer.

  train   --data D --base DIR [--epochs 3]
  predict --data D --base DIR --corpus C --tasks T/tasks.json --out O [--leave-out]
"""
import argparse
import collections
import json
import math
import os
import pickle
import re
import random
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ir_neural_model as N  # noqa: E402


def load(args, d):
    import torch
    import torch.nn as nn
    from transformers import AutoModelForCausalLM, AutoTokenizer
    tok = AutoTokenizer.from_pretrained(args.base)
    try:
        base = AutoModelForCausalLM.from_pretrained(args.base, dtype=torch.float32)
    except TypeError:  # older transformers
        base = AutoModelForCausalLM.from_pretrained(args.base, torch_dtype=torch.float32)
    for p in base.parameters():
        p.requires_grad = False

    class LoRA(nn.Module):
        def __init__(self, inner, r, alpha):
            super().__init__()
            self.inner, self.scale = inner, alpha / r
            self.a = nn.Linear(inner.in_features, r, bias=False)
            self.b = nn.Linear(r, inner.out_features, bias=False)
            nn.init.normal_(self.a.weight, std=1 / r)
            nn.init.zeros_(self.b.weight)

        def forward(self, x):
            return self.inner(x) + self.b(self.a(x)) * self.scale

    wrap = ("q_proj", "k_proj", "v_proj", "o_proj", "up_proj", "down_proj", "gate_proj")
    for module in list(base.modules()):
        for name, child in list(module.named_children()):
            if name in wrap and isinstance(child, nn.Linear):
                setattr(module, name, LoRA(child, args.rank, 2 * args.rank))

    class Model(nn.Module):
        def __init__(self):
            super().__init__()
            self.base = base
            self.word = base.get_input_embeddings()
            self.ir = nn.Embedding(d["n_out"], self.word.embedding_dim)
            nn.init.normal_(self.ir.weight, std=float(self.word.weight.std()))

        def embed(self, ids):
            """ids >= 0 are the base model's tokens; -(k+1) is IR token k."""
            is_ir = ids < 0
            return torch.where(is_ir[..., None], self.ir((-ids - 1).clamp(min=0)), self.word(ids.clamp(min=0)))

        def forward(self, ids, mask, past=None):
            out = self.base.model(inputs_embeds=self.embed(ids), attention_mask=mask, past_key_values=past,
                                  use_cache=past is not None or not self.training)
            return out.last_hidden_state @ self.ir.weight.T, out.past_key_values

    model = Model()
    if not args.random_init:
        init_from_names(model, tok, d)
    return tok, model


def symbol_name(sym):
    """What an IR token says, in words the base model already knows."""
    kind, text = sym
    if kind == "k":
        return text.replace("_", " ")
    if kind == "s":
        return re.sub(r"(?<=[a-z0-9])(?=[A-Z])", " ", text).replace("_", " ")
    if kind in ("w", "c", "a", "n", "i"):
        return text
    return {"{": "{", "}": "}", "[": "[", "]": "]", "q": '"', "/q": '"', "nq": "number", "/nq": "number",
            "ph": "slot " + text, "x": text or "slot"}.get(kind, kind)


def init_from_names(model, tok, d):
    """Start each IR token at the mean embedding of its own name. The IR's names are descriptive
    English ("zone", "Exile", "Grant By Spec Effect"); a randomly initialised table hides that
    from the base model."""
    import torch
    itos, expand = d["out_vocab"], d["expand"]
    word = model.word.weight.detach().float()
    base = {}
    for i in range(len(N.SPECIAL), len(itos)):
        ids = tok.encode(" " + symbol_name(tuple(itos[i])).strip(), add_special_tokens=False)
        if ids:
            base[i] = word[ids].mean(0)
    with torch.no_grad():
        for i, vec in base.items():
            model.ir.weight[i] = vec
        for i, parts in expand.items():
            vecs = [base[b] for b in parts if b in base]
            if vecs:
                model.ir.weight[i] = torch.stack(vecs).mean(0)


def text_ids(tok, d, src, cache):
    """Input as base-model ids: text runs through its tokenizer, IR tokens as negatives."""
    out, run = [], []

    def flush():
        if run:
            key = " ".join(run)
            if key not in cache:
                cache[key] = tok.encode(" " + key, add_special_tokens=False)
            out.extend(cache[key])
            run.clear()

    for x in src:
        if isinstance(x, int):
            flush()
            out.append(-(x + 1))
        else:
            run.append(x)
    flush()
    return out


def rows_of(tok, d, split):
    cache = {}
    return [(text_ids(tok, d, r[3], cache), r[2]) for r in d[split]]


def batches(rows, budget, shuffle, seed=0):
    buckets = collections.defaultdict(list)
    for i, (src, tgt) in enumerate(rows):
        buckets[N.up(len(src) + len(tgt), 64)].append(i)
    out = []
    for length, idx in sorted(buckets.items()):
        if shuffle:
            random.Random(seed * 100003 + length).shuffle(idx)
        size = max(1, budget // length)
        out.extend(idx[at:at + size] for at in range(0, len(idx), size))
    if shuffle:
        random.Random(seed).shuffle(out)
    return out


def collate(rows, b, dev):
    """Left: prompt then target (as IR ids), right padded. -> ids, attention mask, labels."""
    import torch
    seqs = [rows[i][0] + [-(t + 1) for t in rows[i][1]] for i in b]
    n = N.up(max(len(s) for s in seqs), 64)
    ids = torch.zeros(len(b), n, dtype=torch.long)
    mask = torch.zeros(len(b), n, dtype=torch.long)
    labels = torch.full((len(b), n), -100, dtype=torch.long)
    for k, i in enumerate(b):
        s, p = seqs[k], len(rows[i][0])
        ids[k, :len(s)] = torch.tensor(s)
        mask[k, :len(s)] = 1
        # position j predicts token j+1; only target tokens after BOS are scored
        labels[k, p:len(s) - 1] = torch.tensor(rows[i][1][1:])
    return ids.to(dev), mask.to(dev), labels.to(dev)


def trainable(model):
    return [p for p in model.parameters() if p.requires_grad]


def train(args):
    import torch
    import torch.nn.functional as F
    d = pickle.load(open(os.path.join(args.data, "data.pkl"), "rb"))
    tok, model = load(args, d)
    dev = N.device()
    if args.init:  # continue from a trained adapter
        model.load_state_dict(torch.load(args.init, map_location="cpu"), strict=False)
    model.to(dev)
    rows, dev_rows = rows_of(tok, d, "train"), rows_of(tok, d, "dev")
    rows = [r for r in rows if len(r[0]) + len(r[1]) <= args.max_tokens]
    params = trainable(model)
    print(f"{sum(p.numel() for p in params) / 1e6:.1f}M trainable of "
          f"{sum(p.numel() for p in model.parameters()) / 1e6:.0f}M on {dev}; {len(rows)} training cards", flush=True)
    opt = torch.optim.AdamW([{"params": [p for p in params if p is not model.ir.weight], "lr": args.lr},
                             {"params": [model.ir.weight], "lr": args.lr * 5}], weight_decay=0.0)
    base_lr = [g["lr"] for g in opt.param_groups]
    per_epoch = len(batches(rows, args.budget, False))
    total, step, start = per_epoch * args.epochs, 0, time.time()
    ckpt = os.path.join(args.data, args.name)
    for epoch in range(args.epochs):
        model.train()
        seen = loss_sum = 0
        for b in batches(rows, args.budget, True, epoch):
            ids, mask, labels = collate(rows, b, dev)
            warm = min(1.0, (step + 1) / args.warmup)
            decay = 0.05 + 0.95 * 0.5 * (1 + math.cos(math.pi * step / max(1, total)))
            for g, lr in zip(opt.param_groups, base_lr):
                g["lr"] = lr * warm * decay
            try:
                # half precision where the hardware supports it well (not the Mac GPU backend)
                with torch.autocast("cuda", dtype=torch.bfloat16, enabled=dev.type == "cuda"):
                    logits, _ = model(ids, mask)
                loss = F.cross_entropy(logits.float().reshape(-1, logits.size(-1)), labels.reshape(-1), ignore_index=-100)
                opt.zero_grad(set_to_none=True)
                loss.backward()
            except torch.OutOfMemoryError:  # one oversized batch should not end the run
                print(f"  out of memory on a batch of shape {tuple(ids.shape)}; skipped", flush=True)
                del ids, mask, labels
                opt.zero_grad(set_to_none=True)
                torch.cuda.empty_cache()
                continue
            torch.nn.utils.clip_grad_norm_(params, 1.0)
            opt.step()
            step += 1
            n = int((labels != -100).sum())
            seen += n
            loss_sum += loss.item() * n
            if step % args.log == 0:
                print(f"  step {step}/{total} loss {loss_sum / seen:.4f} {time.time() - start:.0f}s", flush=True)
            if args.max_steps and step >= args.max_steps:
                save(model, ckpt)
                return
            if step % args.save_every == 0:
                save(model, ckpt)
        model.eval()
        right = cards = tok_right = toks = 0
        with torch.no_grad():
            for b in batches(dev_rows, args.budget, False):
                ids, mask, labels = collate(dev_rows, b, dev)
                with torch.autocast("cuda", dtype=torch.bfloat16, enabled=dev.type == "cuda"):
                    pred = model(ids, mask)[0].float().argmax(-1)
                scored = labels != -100
                hit = (pred == labels) | ~scored
                right += int(hit.all(1).sum())
                cards += len(b)
                tok_right += int((hit & scored).sum())
                toks += int(scored.sum())
        print(f"epoch {epoch + 1}/{args.epochs} train loss {loss_sum / seen:.4f}  dev token acc "
              f"{tok_right / max(1, toks):.4f}  dev teacher-forced exact {right}/{cards}  "
              f"{time.time() - start:.0f}s", flush=True)
        save(model, ckpt)


def save(model, path):
    import torch
    torch.save({k: v for k, v in model.state_dict().items()
                if ".a.weight" in k or ".b.weight" in k or k == "ir.weight"}, path + ".tmp")
    os.replace(path + ".tmp", path)


def predict(args):
    import torch
    d = pickle.load(open(os.path.join(args.data, "data.pkl"), "rb"))
    tok, model = load(args, d)
    model.load_state_dict(torch.load(os.path.join(args.data, args.name), map_location="cpu"), strict=False)
    dev = N.device()
    model.to(dev).eval()
    tasks = json.load(open(args.tasks))
    if args.limit:
        tasks = tasks[:args.limit]
    if args.shard:  # "i/n": every n-th task starting at i, so several processes can share one GPU
        i, n = map(int, args.shard.split("/"))
        tasks = tasks[i::n]
    os.makedirs(os.path.join(args.out, "pred"), exist_ok=True)
    for task in tasks:
        path = os.path.join(args.out, "pred", task["id"] + ".json")
        if os.path.exists(path):
            os.remove(path)
    why = collections.Counter()
    ab, mixed, why["no units"] = N.build_jobs(args, d, tasks)
    cache, conf, start = {}, [], time.time()
    itos, expand = d["out_vocab"], d["expand"]
    symbols_of = {i: [tuple(itos[b]) for b in expand.get(i, [i])] for i in range(len(N.SPECIAL), d["n_out"])}
    amp = torch.autocast("cuda", dtype=torch.bfloat16, enabled=dev.type == "cuda")
    schema = N.load_schema(args.data, d) if args.schema else None
    if args.candidates > 1:
        os.makedirs(os.path.join(args.out, "cand"), exist_ok=True)

    def valid(state, scores):
        """Tokens that keep the IR well formed, likeliest first -> [(logprob, token, next state)]."""
        out = []
        top_v, top_i = scores.topk(40 if schema else 12)
        for v, i in zip(top_v.tolist(), top_i.tolist()):
            if i == N.EOS:
                if state[1]:
                    out.append((v, i, state))
                continue
            new = N.advance_token(state, symbols_of[i], schema) if i >= len(N.SPECIAL) else None
            if new is not None:
                out.append((v, i, new))
        return out

    def run(prompt, forced):
        """Decode one row per forced prefix -> [(tokens, logprob, ended, [(margin, position, alternative)])]"""
        rows = len(forced)
        ids = torch.tensor([prompt] * rows, device=dev)
        logits, past = model(ids, torch.ones_like(ids))
        got, logp, states = [[] for _ in forced], [0.0] * rows, [((), False)] * rows
        ended, alive, forks = [False] * rows, [True] * rows, [[] for _ in forced]
        for t in range(d["max_len"]):
            scores = torch.log_softmax(logits[:, -1].float(), -1)
            feed = []
            for r in range(rows):
                if not alive[r]:
                    feed.append(N.EOS)
                    continue
                options = valid(states[r], scores[r])
                if t < len(forced[r]):  # replay a prefix chosen by the caller
                    tok = forced[r][t]
                    new = N.advance_token(states[r], symbols_of[tok], schema)
                    pick = (float(scores[r, tok]), tok, new) if new is not None else None
                else:
                    pick = options[0] if options else None
                    if len(options) > 1 and options[1][1] != N.EOS:
                        forks[r].append((options[0][0] - options[1][0], t, options[1][1]))
                if pick is None:
                    alive[r] = False
                    feed.append(N.EOS)
                    continue
                logp[r] += pick[0]
                if pick[1] == N.EOS:
                    ended[r], alive[r] = True, False
                    feed.append(N.EOS)
                    continue
                got[r].append(pick[1])
                states[r] = pick[2]
                feed.append(pick[1])
            if not any(alive):
                break
            logits, past = model(torch.tensor([[-(x + 1)] for x in feed], device=dev), None, past)
        return list(zip(got, logp, ended, forks))

    with torch.no_grad(), amp:
        for k, (tid, src, slots) in enumerate(mixed):
            prompt = text_ids(tok, d, src, cache) + [-(N.BOS + 1)]
            got, logp, ended, forks = run(prompt, [[]])[0]
            if args.candidates > 1:
                # alternatives: take the runner-up token at the least certain steps, then continue greedily
                found = [(got, logp)] if ended else []
                branch = [got[:t] + [alt] for _, t, alt in sorted(forks)[:args.candidates - 1]]
                if branch:
                    found += [(g, lp) for g, lp, e, _ in run(prompt, branch) if e]
                made = [(N.finish(ab, itos, expand, g, slots), lp) for g, lp in found]
                json.dump([{"ir": m, "logp": lp} for m, lp in made if not isinstance(m, str)],
                          open(os.path.join(args.out, "cand", tid + ".json"), "w"))
            if (k + 1) % args.progress == 0:
                print(f"  {k + 1}/{len(mixed)} {time.time() - start:.0f}s", file=sys.stderr, flush=True)
            if not ended:
                why["no end"] += 1
                continue
            made = N.finish(ab, itos, expand, got, slots)
            if isinstance(made, str):
                why[made] += 1
                continue
            json.dump(made, open(os.path.join(args.out, "pred", tid + ".json"), "w"))
            conf.append(f"{tid} {math.exp(logp):.4f} pretrained")
            why["answered"] += 1
    open(os.path.join(args.out, "conf_neural.txt"), "w").write("\n".join(conf) + "\n")
    print(f"tasks {len(tasks)}: " + ", ".join(f"{k} {v}" for k, v in sorted(why.items())), file=sys.stderr)


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("mode", choices=["train", "predict"])
    ap.add_argument("--data", required=True)
    ap.add_argument("--base", required=True)
    ap.add_argument("--name", default="pretrained.pt")
    ap.add_argument("--corpus")
    ap.add_argument("--tasks")
    ap.add_argument("--out")
    ap.add_argument("--limit", type=int, default=0)
    ap.add_argument("--leave-out", action="store_true")
    ap.add_argument("--candidates", type=int, default=1, help="predict: also write this many alternative decodings per card")
    ap.add_argument("--progress", type=int, default=50)
    ap.add_argument("--shard")
    ap.add_argument("--init", help="train: adapter file to start from")
    ap.add_argument("--schema", action="store_true", help="predict: only allow keys and values the IR permits where they stand")
    ap.add_argument("--random-init", action="store_true", help="do not initialise IR tokens from their names")
    ap.add_argument("--task", choices=["ir", "text", "fix"], help="predict: the card's IR, or the card in wording the parser accepts")
    ap.add_argument("--rank", type=int, default=16)
    ap.add_argument("--epochs", type=int, default=3)
    ap.add_argument("--budget", type=int, default=3000, help="padded tokens per batch")
    ap.add_argument("--max-tokens", type=int, default=768)
    ap.add_argument("--lr", type=float, default=2e-4)
    ap.add_argument("--warmup", type=int, default=200)
    ap.add_argument("--log", type=int, default=20)
    ap.add_argument("--max-steps", type=int, default=0)
    ap.add_argument("--save-every", type=int, default=250)
    a = ap.parse_args()
    {"train": train, "predict": predict}[a.mode](a)
