"""The models the scripts convert: where each is published, at which revision, the sha256 of every
file that holds weights or tells the loader what to build, and the loader that runs it.

A model is named with `--model`; without it, CodeRankEmbed, the model codeglance ships.
"""
import importlib
import json
from dataclasses import dataclass
from pathlib import Path

DEFAULT = "coderankembed"


@dataclass(frozen=True)
class Model:
    """`id` names the vector space in codeglance's cache; `loader` is a module with
    `QUERY_PREFIX` and `load(folder) -> (embedder, tokenizer)`, the embedder taking one
    padded `input_ids` and `attention_mask` row to a unit vector of `dims`."""

    id: str
    dims: int
    repo: str
    revision: str
    files: tuple
    sha256: dict
    loader: str

    def load(self, model_dir: Path):
        return importlib.import_module(self.loader).load(model_dir)

    @property
    def query_prefix(self) -> str:
        return importlib.import_module(self.loader).QUERY_PREFIX

    def description(self) -> str:
        """What codeglance reads beside the converted package (`<name>.json`) to run it."""
        return json.dumps({"id": self.id, "dims": self.dims, "query_prefix": self.query_prefix}, indent=2) + "\n"


PACKAGE_SUFFIX = ".mlpackage"


def description_path(package: Path) -> Path:
    """Where the description goes beside `package`: its name without `.mlpackage`, then `.json`.
    Only that suffix is dropped, as codeglance reads it: `qwen3-0.6b` gives `qwen3-0.6b.json`."""
    name = package.name
    stem = name[: -len(PACKAGE_SUFFIX)] if name.endswith(PACKAGE_SUFFIX) else name
    return package.with_name(stem + ".json")


_QWEN3_FILES = (
    "config.json",
    "model.safetensors",
    "tokenizer.json",
    "tokenizer_config.json",
    "config_sentence_transformers.json",
    "1_Pooling/config.json",
)

MODELS = {
    "coderankembed": Model(
        id="coderankembed-3c4b608",
        dims=768,
        repo="nomic-ai/CodeRankEmbed",
        revision="3c4b60807d71f79b43f3c4363786d9493691f8b1",
        files=(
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
        ),
        # The model's own Python is executed by the loader, so it is pinned like the weights.
        sha256={
            "model.safetensors": "827529bcd58aef0d9082e66eeff7e7d53a02f62bd005f841a26b3d3e2fb17ebe",
            "configuration_hf_nomic_bert.py": "8632792e922e62ab1a6feaab15baf406e223c0547a21de23ab4f520b2b36d674",
            "modeling_hf_nomic_bert.py": "502ccfb9c2d5dac976109ac2f04dc3125d8540329e5d4af92bc587d6dc65edcd",
            "tokenizer.json": "91f1def9b9391fdabe028cd3f3fcc4efd34e5d1f08c3bf2de513ebb5911a1854",
            "config.json": "5ff856a41d0f53ef2d74520627d464bd75c2efd8f26f381bd528654895c29b6c",
        },
        loader="coderank_loader",
    ),
    "qwen3-embedding-0.6b": Model(
        id="qwen3-embedding-0.6b-97b0c61",
        dims=1024,
        repo="Qwen/Qwen3-Embedding-0.6B",
        revision="97b0c614be4d77ee51c0cef4e5f07c00f9eb65b3",
        files=_QWEN3_FILES,
        sha256={
            "model.safetensors": "0437e45c94563b09e13cb7a64478fc406947a93cb34a7e05870fc8dcd48e23fd",
            "tokenizer.json": "def76fb086971c7867b829c23a26261e38d9d74e02139253b38aeb9df8b4b50a",
            "tokenizer_config.json": "253153d0738ceb4c668d2eff957714dd2bea0b56de772a9fdccd96cbf517e6a0",
            "config.json": "b5bf1f51fc45be473a54718cef92448d90a1be001bf9b9a44b8c7f10a19feaa9",
        },
        loader="qwen3_loader",
    ),
    # Qwen3-Embedding-0.6B fine-tuned for code search; the same architecture and tokenizer.
    "papr-embed-code-1-0.6b": Model(
        id="papr-embed-code-1-0.6b-4596a34",
        dims=1024,
        repo="papr-ai/papr-embed-code-1-0.6b",
        revision="4596a3478f5bc1898d9fae1afad200201ca741e1",
        files=_QWEN3_FILES,
        sha256={
            "model.safetensors": "20e138a181e67f7f53bb6198a47b00ff862f8995a7bca73baf56ba2783f5b72b",
            "tokenizer.json": "def76fb086971c7867b829c23a26261e38d9d74e02139253b38aeb9df8b4b50a",
            "tokenizer_config.json": "099a4c302ab7218ab1b0ebfb1d45d207ba4962d8082e24b73ec9f7774edd0967",
            "config.json": "e480916821087b9288eca6dfb7c2e7ee9912bd31950d018729c5d62aa8f76903",
        },
        loader="qwen3_loader",
    ),
}


def named(argv):
    """`[--model NAME] ARG...` -> (the model, the other arguments); unknown names are refused."""
    args = list(argv)
    name = DEFAULT
    if args[:1] == ["--model"]:
        if len(args) < 2 or args[1] not in MODELS:
            raise SystemExit(f"--model takes one of: {', '.join(MODELS)}")
        name, args = args[1], args[2:]
    return MODELS[name], args
