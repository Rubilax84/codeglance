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
$PY -I check.py "$MODEL"             # the weights are the trained model
$PY -I convert.py "$MODEL" ~/.cache/codeglance/coreml/CodeRankEmbed-3c4b608.mlpackage
$PY -I placement.py ~/.cache/codeglance/coreml/CodeRankEmbed-3c4b608.mlpackage
```

Those two paths are where codeglance looks by default: the model, and
`tokenizer.json` in the weights folder. Anywhere else, pass
`--model <path to .mlpackage>` (or set `CODEGLANCE_MODEL`) and put
`tokenizer.json` beside it or pass `--tokenizer`.

## Other models

`fetch.py`, `check.py` and `convert.py` take `--model <name>` first; the
names, their pinned revisions and checksums are in `models.py`, and each
names its loader (`coderank_loader.py`, `qwen3_loader.py`). Without it the
model is CodeRankEmbed, as above. Measured against it in #17 (results in
[the evaluation set](../../eval/README.md)), not shipped:

| name | weights | licence | dimensions |
|---|---|---|--:|
| `qwen3-embedding-0.6b` | [Qwen/Qwen3-Embedding-0.6B](https://huggingface.co/Qwen/Qwen3-Embedding-0.6B) | Apache 2.0 | 1024 |
| `papr-embed-code-1-0.6b` | [papr-ai/papr-embed-code-1-0.6b](https://huggingface.co/papr-ai/papr-embed-code-1-0.6b), Qwen3-Embedding-0.6B fine-tuned for code search | Apache 2.0 | 1024 |

```bash
M=~/.cache/codeglance/coreml/m17     # anywhere but the default folder
$PY -I fetch.py --model qwen3-embedding-0.6b $M/Qwen3-Embedding-0.6B-97b0c61
$PY -I check.py --model qwen3-embedding-0.6b $M/Qwen3-Embedding-0.6B-97b0c61
$PY -I convert.py --model qwen3-embedding-0.6b $M/Qwen3-Embedding-0.6B-97b0c61 $M/out/Qwen3-Embedding-0.6B-97b0c61.mlpackage
codeglance --model $M/out/Qwen3-Embedding-0.6B-97b0c61.mlpackage \
  --tokenizer $M/Qwen3-Embedding-0.6B-97b0c61/tokenizer.json search "..."
```

- `convert.py` writes `<name>.json` beside the package: the id of its
  vector space (part of every cache key, so two models never share
  vectors), its dimensions and the prefix a question gets. codeglance
  reads it; a package without one is CodeRankEmbed, and one that cannot
  be read is refused rather than taken for CodeRankEmbed.
- **Qwen3** (`qwen3_loader.py`) is a causal decoder pooled at its last
  token, `<|endoftext|>`, which its `tokenizer.json` appends itself. Right
  padding never reaches a real token, so the model needs no mask inside;
  the attention mask only says which token is last. Its RMSNorm squares a
  residual that reaches about 6,000, past FP16's range: the loader
  computes it as LayerNorm of `[x, -x]`, the same value (the trick of
  papr's own conversion). Converted at the same 128, 256 and 512 tokens
  as CodeRankEmbed; worst cosine to PyTorch 0.99991 (Qwen3) and 0.99997
  (papr), 2.5 minutes and 9.4 GB of memory each.
- A question is prefixed with
  `Instruct: Given a question about coding, retrieval code or passage that can solve user's question\nQuery:`,
  the instruction both were evaluated with on CoIR's question-to-code
  tasks (papr's `task_prompts.json`); code is embedded bare, as both model
  cards say.
- papr publishes a Core ML build of its own
  (`papr-ai/papr-embed-code-1-0.6b-CoreML`), with functions `len_64`,
  `len_256`, `len_1024` and a `last_index` input instead of the attention
  mask. It is not used: converting the weights here gives the inputs and
  lengths codeglance already feeds, and the same lengths as CodeRankEmbed
  for the comparison.
- `test_scripts.py` checks the scripts' own logic without a download:
  `$PY -I -m unittest discover -s scripts/coreml -p 'test_*.py'` from the
  repository.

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
