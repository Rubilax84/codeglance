"""Loads a Qwen3 embedding model (Qwen3-Embedding-0.6B, or a fine-tune of it) from a local folder, safetensors only.

The model is a causal decoder pooled at its last token: right padding never reaches a real
token, so the attention mask only says where the last one is.
"""
from pathlib import Path

import torch
import transformers.models.qwen3.modeling_qwen3 as qwen3
from transformers import AutoModel, AutoTokenizer

# The instruction Qwen3-Embedding and papr-embed-code were evaluated with on CoIR's
# question-to-code tasks (CosQA, StackOverflowQA: papr's task_prompts.json); code is embedded bare.
QUERY_PREFIX = "Instruct: Given a question about coding, retrieval code or passage that can solve user's question\nQuery:"


def _rms_norm_in_fp16_range(self, x):
    """RMSNorm as LayerNorm of [x, -x]: the same value, but no x² of a residual near 6,000 overflows FP16."""
    width = x.shape[-1]
    both = torch.cat([x, -x], -1)
    return self.weight * torch.nn.functional.layer_norm(both, (2 * width,), eps=self.variance_epsilon)[..., :width]


def load(model_dir: Path):
    if any(model_dir.glob("*.bin")) or any(model_dir.glob("*.pt")):
        raise SystemExit("refusing: a pickle file lies next to the weights")
    qwen3.Qwen3RMSNorm.forward = _rms_norm_in_fp16_range
    model = AutoModel.from_pretrained(
        str(model_dir), dtype=torch.float32, attn_implementation="eager", use_safetensors=True, local_files_only=True
    ).eval()
    tok = AutoTokenizer.from_pretrained(str(model_dir), local_files_only=True)
    tok.padding_side = "right"
    return LastTokenEmbedder(model).eval(), tok


class LastTokenEmbedder(torch.nn.Module):
    """input_ids + attention_mask (one right-padded row) -> the L2-normalized vector of its last real token."""

    def __init__(self, model):
        super().__init__()
        self.model = model

    def forward(self, input_ids, attention_mask):
        hidden = self.model(input_ids=input_ids).last_hidden_state[0]
        last = attention_mask.sum(-1) - 1
        vector = torch.index_select(hidden, 0, last)
        vector = vector / vector.abs().amax(-1, keepdim=True)  # squares stay under 1 in FP16
        return vector / torch.sqrt((vector * vector).sum(-1, keepdim=True))
