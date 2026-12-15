"""Loads the pinned CodeRankEmbed from a local folder without trust_remote_code or pickle."""
import importlib.util
import sys
from pathlib import Path

import torch
from safetensors.torch import load_file
from transformers import AutoTokenizer

QUERY_PREFIX = "Represent this query for searching relevant code: "


def _load_module(name, path, package):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    module.__package__ = package
    sys.modules[name] = module
    spec.loader.exec_module(module)
    return module


def load(model_dir: Path):
    if (model_dir / "pytorch_model.bin").exists():
        raise SystemExit("refusing: a pickle file lies next to the weights")
    package = "coderank_pinned"
    sys.modules[package] = type(sys)(package)
    conf = _load_module(f"{package}.configuration_hf_nomic_bert", model_dir / "configuration_hf_nomic_bert.py", package)
    modeling = _load_module(f"{package}.modeling_hf_nomic_bert", model_dir / "modeling_hf_nomic_bert.py", package)
    config = conf.NomicBertConfig.from_pretrained(str(model_dir))
    model = modeling.NomicBertModel(config, add_pooling_layer=False)
    result = model.load_state_dict(load_file(str(model_dir / "model.safetensors")), strict=False)
    if result.missing_keys or result.unexpected_keys:
        raise SystemExit(f"weights did not load: {result}")
    return ClsEmbedder(model).eval(), AutoTokenizer.from_pretrained(str(model_dir))


class ClsEmbedder(torch.nn.Module):
    """input_ids + attention_mask -> the L2-normalized CLS vector, the model's own pooling."""

    def __init__(self, model):
        super().__init__()
        self.model = model

    def forward(self, input_ids, attention_mask):
        out = self.model(input_ids=input_ids, attention_mask=attention_mask)
        hidden = out[0] if isinstance(out, tuple) else out.last_hidden_state
        return torch.nn.functional.normalize(hidden[:, 0], dim=-1)
