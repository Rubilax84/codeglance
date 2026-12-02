"""Converts CodeRankEmbed to Core ML (FP16, CPU + Neural Engine) and checks it against PyTorch."""
import sys
from pathlib import Path

import coremltools as ct
import numpy as np
import torch

from coderank_loader import QUERY_PREFIX, ClsEmbedder, load

MODEL_DIR = Path(sys.argv[1])
OUT = Path(sys.argv[2])
SEQ_LEN = 512
MIN_COSINE = 0.999

model, tok = load(MODEL_DIR)
embedder = ClsEmbedder(model).eval()

example = tok(["hello"], padding="max_length", max_length=SEQ_LEN, return_tensors="pt")
with torch.no_grad():
    embedder(example["input_ids"], example["attention_mask"])  # fills the rotary cos/sin cache before tracing
    traced = torch.jit.trace(embedder, (example["input_ids"], example["attention_mask"]), strict=False, check_trace=False)

mlmodel = ct.convert(
    traced,
    inputs=[
        ct.TensorType(name="input_ids", shape=(1, SEQ_LEN), dtype=np.int32),
        ct.TensorType(name="attention_mask", shape=(1, SEQ_LEN), dtype=np.int32),
    ],
    outputs=[ct.TensorType(name="embedding")],
    compute_precision=ct.precision.FLOAT16,
    compute_units=ct.ComputeUnit.CPU_AND_NE,
    minimum_deployment_target=ct.target.macOS15,
)
mlmodel.save(str(OUT))

samples = [
    QUERY_PREFIX + "compute the total price of an order with shipping",
    "function orderTotal(items, shipping) { return items.reduce((s, i) => s + i.price * i.qty, 0) + shipping; }",
    "export class OrdersState { @Action(LoadOrders) load(ctx) { return this.api.list().pipe(tap((rows) => ctx.patchState({ rows }))); } }",
    "fn main() { println!(\"hi\"); }",
    "a " * 400,
]
worst = 1.0
for text in samples:
    batch = tok([text], padding="max_length", truncation=True, max_length=SEQ_LEN, return_tensors="pt")
    with torch.no_grad():
        ref = embedder(batch["input_ids"], batch["attention_mask"]).numpy()[0]
    got = mlmodel.predict({
        "input_ids": batch["input_ids"].numpy().astype(np.int32),
        "attention_mask": batch["attention_mask"].numpy().astype(np.int32),
    })["embedding"][0]
    cosine = float(np.dot(ref, got) / (np.linalg.norm(ref) * np.linalg.norm(got)))
    worst = min(worst, cosine)
    print(f"cosine {cosine:.6f}  {text[:50]!r}")
print(f"worst {worst:.6f}")
if worst < MIN_COSINE:
    raise SystemExit(f"FAIL: worst cosine {worst:.6f} < {MIN_COSINE}")
print("CONVERSION OK")
