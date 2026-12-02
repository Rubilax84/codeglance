"""Downloads CodeRankEmbed at a pinned revision and checks every file that runs or holds weights."""
import hashlib
import sys
from pathlib import Path

from huggingface_hub import snapshot_download

REPO = "nomic-ai/CodeRankEmbed"
REVISION = "3c4b60807d71f79b43f3c4363786d9493691f8b1"
FILES = [
    "config.json",
    "config_sentence_transformers.json",
    "configuration_hf_nomic_bert.py",
    "model.safetensors",
    "modeling_hf_nomic_bert.py",
    "modules.json",
    "sentence_bert_config.json",
    "special_tokens_map.json",
    "tokenizer.json",
    "tokenizer_config.json",
    "vocab.txt",
    "1_Pooling/config.json",
]
# The model's own Python is executed by the loader, so it is pinned like the weights.
SHA256 = {
    "model.safetensors": "827529bcd58aef0d9082e66eeff7e7d53a02f62bd005f841a26b3d3e2fb17ebe",
    "configuration_hf_nomic_bert.py": "8632792e922e62ab1a6feaab15baf406e223c0547a21de23ab4f520b2b36d674",
    "modeling_hf_nomic_bert.py": "502ccfb9c2d5dac976109ac2f04dc3125d8540329e5d4af92bc587d6dc65edcd",
    "tokenizer.json": "91f1def9b9391fdabe028cd3f3fcc4efd34e5d1f08c3bf2de513ebb5911a1854",
    "config.json": "5ff856a41d0f53ef2d74520627d464bd75c2efd8f26f381bd528654895c29b6c",
}


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as file:
        for chunk in iter(lambda: file.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def verify(model_dir: Path) -> None:
    for name, expected in SHA256.items():
        got = sha256(model_dir / name)
        if got != expected:
            raise SystemExit(f"FAIL: {name} has sha256 {got}, expected {expected}")
    print("FETCH OK")


if __name__ == "__main__":
    target = Path(sys.argv[1])
    snapshot_download(REPO, revision=REVISION, local_dir=target, allow_patterns=FILES)
    verify(target)
