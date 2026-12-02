# Converting the embedding model to Core ML

The semantic search runs [CodeRankEmbed](https://huggingface.co/nomic-ai/CodeRankEmbed)
(MIT, 137M parameters, 768 dimensions) on the Apple Neural Engine. These
scripts make the Core ML model from the published weights; nothing they
download or produce is committed.

```bash
python3.13 -m venv ~/.cache/codeglance/convert
~/.cache/codeglance/convert/bin/pip install -r requirements.txt
PY=~/.cache/codeglance/convert/bin/python
MODEL=~/.cache/codeglance/models/CodeRankEmbed-3c4b608
$PY -I fetch.py "$MODEL"          # pinned revision, sha256 of weights and code
$PY check.py "$MODEL"             # the weights are the trained model
$PY convert.py "$MODEL" ~/.cache/codeglance/coreml/CodeRankEmbed-3c4b608.mlpackage
$PY placement.py ~/.cache/codeglance/coreml/CodeRankEmbed-3c4b608.mlpackage
```

Those two paths are where codeglance looks by default: the model, and
`tokenizer.json` in the weights folder. Anywhere else, pass
`--model <path to .mlpackage>` (or set `CODEGLANCE_MODEL`) and put
`tokenizer.json` beside it or pass `--tokenizer`.

- `fetch.py` downloads only the listed files at one revision and refuses
  any whose sha256 differs; `coderank_loader.py` loads the model's own
  Python from that folder (no `trust_remote_code`) and refuses a pickle
  next to the weights.
- `convert.py` traces the model with CLS pooling and L2 normalisation and
  converts it to an FP16 ML program for the CPU and the Neural Engine
  (macOS 15), once per input length - 128, 256 and 512 tokens - saved as
  the functions `tokens_128`, `tokens_256`, `tokens_512` of one
  multifunction package that shares the weights. codeglance pads a chunk
  to the shortest that holds it. It fails if any code sample's cosine to
  PyTorch is under 0.999 at any length (a NaN fails too).
- Why not one model with enumerated shapes: tried, its compute plan put
  every operation on the CPU (slower than the CPU-only model) and its
  outputs were NaN.
- `placement.py` prints which device each operation of the default
  function is planned on and the time per chunk of every length on the
  Neural Engine and on the CPU. Measured on an M-series Mac: 4.1, 7.7 and
  19.8 ms for 128, 256 and 512 tokens (CPU only: 14.3, 24.5, 46.1 ms);
  523 of 535 operations on the Neural Engine.

A query is prefixed with `Represent this query for searching relevant code: `;
code is embedded as it is.
