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
$PY convert.py "$MODEL" ~/.cache/codeglance/coreml/CodeRankEmbed-3c4b608-512.mlpackage
$PY placement.py ~/.cache/codeglance/coreml/CodeRankEmbed-3c4b608-512.mlpackage
```

- `fetch.py` downloads only the listed files at one revision and refuses
  any whose sha256 differs; `coderank_loader.py` loads the model's own
  Python from that folder (no `trust_remote_code`) and refuses a pickle
  next to the weights.
- `convert.py` traces the model with CLS pooling and L2 normalisation,
  converts it to an FP16 ML program for the CPU and the Neural Engine
  (macOS 15, 512 tokens) and fails if any sample's cosine to PyTorch is
  under 0.999.
- `placement.py` prints which device each operation is planned on and the
  time per 512-token chunk on the Neural Engine and on the CPU.

A query is prefixed with `Represent this query for searching relevant code: `;
code is embedded as it is.
