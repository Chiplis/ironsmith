#!/usr/bin/env python3
"""ir_pretrained_model.py's fine-tune on Apple's MLX instead of PyTorch's Metal backend.

Same data, batches, adapters and IR embedding table, so step time and early loss compare directly.

  train --data D --base DIR [--epochs 2] [--dtype bfloat16|float32] [--max-steps N]
"""
import argparse
import math
import os
import pickle
import sys
import time

import mlx.core as mx
import mlx.nn as nn
import mlx.optimizers as optim
import numpy as np
from mlx.utils import tree_flatten
from mlx_lm import load as load_lm
from mlx_lm.tuner.utils import linear_to_lora_layers

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ir_neural_model as N  # noqa: E402
import ir_pretrained_model as P  # noqa: E402

LORA_KEYS = ["self_attn.q_proj", "self_attn.k_proj", "self_attn.v_proj", "self_attn.o_proj",
             "mlp.gate_proj", "mlp.up_proj", "mlp.down_proj"]


class Model(nn.Module):
    def __init__(self, lm, n_out):
        super().__init__()
        self.lm = lm
        word = lm.model.embed_tokens.weight
        self.ir = nn.Embedding(n_out, word.shape[1])
        self.ir.weight = mx.random.normal(self.ir.weight.shape) * float(mx.std(word.astype(mx.float32)))

    def __call__(self, ids):
        """ids >= 0 are the base model's tokens; -(k+1) is IR token k."""
        is_ir = ids < 0
        base = self.lm.model.embed_tokens(mx.maximum(ids, 0))
        emb = mx.where(is_ir[..., None], self.ir(mx.maximum(-ids - 1, 0)).astype(base.dtype), base)
        hidden = self.lm.model(None, input_embeddings=emb)
        return hidden.astype(mx.float32) @ self.ir.weight.T


def collate(rows, b):
    seqs = [rows[i][0] + [-(t + 1) for t in rows[i][1]] for i in b]
    n = N.up(max(len(s) for s in seqs), 64)
    ids = np.zeros((len(b), n), dtype=np.int32)
    labels = np.full((len(b), n), -100, dtype=np.int32)
    for k, i in enumerate(b):
        s, p = seqs[k], len(rows[i][0])
        ids[k, :len(s)] = s
        labels[k, p:len(s) - 1] = rows[i][1][1:]
    return mx.array(ids), mx.array(labels)


def loss_fn(model, ids, labels):
    logits = model(ids)
    scored = labels != -100
    ce = nn.losses.cross_entropy(logits, mx.maximum(labels, 0), reduction="none")
    return (ce * scored).sum() / scored.sum()


def train(args):
    from transformers import AutoTokenizer
    d = pickle.load(open(os.path.join(args.data, "data.pkl"), "rb"))
    tok = AutoTokenizer.from_pretrained(args.base)
    lm, _ = load_lm(args.base)
    lm.freeze()
    linear_to_lora_layers(lm, len(lm.layers), {"rank": args.rank, "scale": 2.0, "dropout": 0.0, "keys": LORA_KEYS})
    if args.dtype == "float32":
        lm.set_dtype(mx.float32)
    model = Model(lm, d["n_out"])
    rows = [r for r in P.rows_of(tok, d, "train") if len(r[0]) + len(r[1]) <= args.max_tokens]
    dev_rows = P.rows_of(tok, d, "dev")
    params = tree_flatten(model.trainable_parameters())
    print(f"{sum(v.size for _, v in params) / 1e6:.1f}M trainable of "
          f"{sum(v.size for _, v in tree_flatten(model.parameters())) / 1e6:.0f}M on MLX "
          f"({lm.model.embed_tokens.weight.dtype}); {len(rows)} training cards", flush=True)
    per_epoch = len(P.batches(rows, args.budget, False))
    total = per_epoch * args.epochs

    def schedule(step):
        warm = mx.minimum(1.0, (step + 1) / args.warmup)
        return args.lr * warm * (0.05 + 0.95 * 0.5 * (1 + mx.cos(math.pi * step / max(1, total))))

    # the IR table starts from noise and learns at five times the adapters' rate, as in PyTorch
    opt = optim.MultiOptimizer([optim.AdamW(learning_rate=schedule, weight_decay=0.0),
                                optim.AdamW(learning_rate=lambda s: 5 * schedule(s), weight_decay=0.0)],
                               [lambda name, _: not name.startswith("ir.")])
    grad_fn = nn.value_and_grad(model, loss_fn)
    step, start = 0, time.time()
    for epoch in range(args.epochs):
        seen = loss_sum = 0
        for b in P.batches(rows, args.budget, True, epoch):
            ids, labels = collate(rows, b)
            loss, grads = grad_fn(model, ids, labels)
            grads, _ = optim.clip_grad_norm(grads, 1.0)
            opt.update(model, grads)
            mx.eval(model.parameters(), opt.state, loss)
            step += 1
            n = int((labels != -100).sum())
            seen += n
            loss_sum += loss.item() * n
            if step % args.log == 0:
                print(f"  step {step}/{total} loss {loss_sum / seen:.4f} {time.time() - start:.0f}s "
                      f"peak memory {mx.get_peak_memory() / 2**30:.1f}G", flush=True)
            if args.max_steps and step >= args.max_steps:
                return
            if step % args.save_every == 0:
                model.save_weights(os.path.join(args.data, args.name), )
        right = cards = tok_right = toks = 0
        for b in P.batches(dev_rows, args.budget, False):
            ids, labels = collate(dev_rows, b)
            pred = mx.argmax(model(ids), -1)
            scored = labels != -100
            hit = (pred == labels) | ~scored
            right += int(hit.all(1).sum())
            cards += len(b)
            tok_right += int((hit & scored).sum())
            toks += int(scored.sum())
        print(f"epoch {epoch + 1}/{args.epochs} train loss {loss_sum / seen:.4f}  dev token acc "
              f"{tok_right / max(1, toks):.4f}  dev teacher-forced exact {right}/{cards}  "
              f"{time.time() - start:.0f}s", flush=True)
        model.save_weights(os.path.join(args.data, args.name))


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("mode", choices=["train"])
    ap.add_argument("--data", required=True)
    ap.add_argument("--base", required=True)
    ap.add_argument("--name", default="pretrained_mlx.safetensors")
    ap.add_argument("--dtype", choices=["bfloat16", "float32"], default="bfloat16")
    ap.add_argument("--rank", type=int, default=16)
    ap.add_argument("--epochs", type=int, default=2)
    ap.add_argument("--budget", type=int, default=3000)
    ap.add_argument("--max-tokens", type=int, default=768)
    ap.add_argument("--lr", type=float, default=2e-4)
    ap.add_argument("--warmup", type=int, default=200)
    ap.add_argument("--log", type=int, default=10)
    ap.add_argument("--max-steps", type=int, default=0)
    ap.add_argument("--save-every", type=int, default=250)
    train(ap.parse_args())
