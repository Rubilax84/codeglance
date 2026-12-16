"""Converts a model to Core ML (FP16, CPU + Neural Engine) and checks it against PyTorch at every length.

    convert.py [--model NAME] FOLDER OUT.mlpackage      (models.py lists the names; CodeRankEmbed by default)

One fixed-shape model per sequence length, packed as the functions `tokens_<N>` of one
multifunction .mlpackage that shares the weights. Enumerated shapes were tried first: the
compute plan put every operation on the CPU (4x slower than CPU-only) and the outputs were NaN.
Beside the package goes `OUT.json`, the id, dimensions and query prefix codeglance runs it with.
"""
import sys
import tempfile
from pathlib import Path

import coremltools as ct
import numpy as np
import torch

sys.path.insert(0, str(Path(__file__).resolve().parent))  # run with -I: the scripts, never the current folder
from models import description_path, named  # noqa: E402

MODEL, (MODEL_DIR, OUT) = named(sys.argv[1:])
MODEL_DIR, OUT = Path(MODEL_DIR), Path(OUT)
SEQ_LENS = (128, 256, 512)
FUNCTION = "tokens_{}"
MIN_COSINE = 0.999

embedder, tok = MODEL.load(MODEL_DIR)


def convert(seq_len, out):
    example = tok(["hello"], padding="max_length", max_length=seq_len, return_tensors="pt")
    with torch.no_grad():
        embedder(example["input_ids"], example["attention_mask"])  # fills the rotary cos/sin cache before tracing
        traced = torch.jit.trace(embedder, (example["input_ids"], example["attention_mask"]), strict=False, check_trace=False)
    ct.convert(
        traced,
        inputs=[
            ct.TensorType(name="input_ids", shape=(1, seq_len), dtype=np.int32),
            ct.TensorType(name="attention_mask", shape=(1, seq_len), dtype=np.int32),
        ],
        outputs=[ct.TensorType(name="embedding")],
        compute_precision=ct.precision.FLOAT16,
        compute_units=ct.ComputeUnit.CPU_AND_NE,
        minimum_deployment_target=ct.target.macOS15,
    ).save(str(out))


with tempfile.TemporaryDirectory() as work:
    descriptor = ct.utils.MultiFunctionDescriptor()
    for seq_len in SEQ_LENS:
        single = Path(work) / f"{seq_len}.mlpackage"
        convert(seq_len, single)
        descriptor.add_function(str(single), src_function_name="main", target_function_name=FUNCTION.format(seq_len))
    descriptor.default_function_name = FUNCTION.format(max(SEQ_LENS))
    ct.utils.save_multifunction(descriptor, str(OUT))
description_path(OUT).write_text(MODEL.description())

samples = [
    MODEL.query_prefix + "compute the total price of an order with shipping",
    "function orderTotal(items, shipping) { return items.reduce((s, i) => s + i.price * i.qty, 0) + shipping; }",
    "export class OrdersState { @Action(LoadOrders) load(ctx) { return this.api.list().pipe(tap((rows) => ctx.patchState({ rows }))); } }",
    "fn main() { println!(\"hi\"); }",
    # Real code past 512 tokens, so every length is filled to its last position.
    Path(torch.nn.modules.module.__file__).read_text()[:8000],
]
# One token repeated is an FP16 stress, not code: its cosine is printed, not gated (0.995 at 256).
stress = ["a " * 400]
worst = 1.0
for seq_len in SEQ_LENS:
    mlmodel = ct.models.MLModel(str(OUT), compute_units=ct.ComputeUnit.CPU_AND_NE, function_name=FUNCTION.format(seq_len))
    for text in samples + stress:
        batch = tok([text], padding="max_length", truncation=True, max_length=seq_len, return_tensors="pt")
        with torch.no_grad():
            ref = embedder(batch["input_ids"], batch["attention_mask"]).numpy()[0]
        got = mlmodel.predict({
            "input_ids": batch["input_ids"].numpy().astype(np.int32),
            "attention_mask": batch["attention_mask"].numpy().astype(np.int32),
        })["embedding"][0]
        cosine = float(np.dot(ref, got) / (np.linalg.norm(ref) * np.linalg.norm(got)))
        if not np.isfinite(cosine):  # min() keeps 1.0 over a NaN, so a broken model would pass
            cosine = float("-inf")
        gated = text not in stress
        if gated:
            worst = min(worst, cosine)
        print(f"{seq_len:>4}  cosine {cosine:.6f}  {'' if gated else '(not gated) '}{text[:50]!r}")
print(f"worst {worst:.6f}")
if worst < MIN_COSINE:
    raise SystemExit(f"FAIL: worst cosine {worst:.6f} < {MIN_COSINE}")
print("CONVERSION OK")
