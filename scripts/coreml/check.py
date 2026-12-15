"""Checks the downloaded weights are the trained model: a query lands closest to the code it describes.

    check.py [--model NAME] FOLDER
"""
import sys
from pathlib import Path

import torch

sys.path.insert(0, str(Path(__file__).resolve().parent))  # run with -I: the scripts, never the current folder
from models import named  # noqa: E402

model, (folder,) = named(sys.argv[1:])
embedder, tok = model.load(Path(folder))


def embed(text):
    batch = tok([text], truncation=True, max_length=512, return_tensors="pt")
    with torch.no_grad():
        return embedder(batch["input_ids"], batch["attention_mask"])


query = embed(model.query_prefix + "compute the total price of an order with shipping")
codes = torch.cat([embed(code) for code in [
    "function orderTotal(items, shipping) { return items.reduce((s, i) => s + i.price * i.qty, 0) + shipping; }",
    "function parseColor(hex) { return { r: parseInt(hex.slice(1, 3), 16), g: parseInt(hex.slice(3, 5), 16) }; }",
    "class Logger { warn(msg) { console.warn(msg); } }",
]])
scores = (query @ codes.T).squeeze(0).tolist()
print("scores:", [round(s, 3) for s in scores])
if scores[0] != max(scores):
    raise SystemExit("FAIL: the matching code is not the closest")
print("REFERENCE OK")
