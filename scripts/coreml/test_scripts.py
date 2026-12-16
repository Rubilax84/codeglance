"""The scripts' own logic, without downloading or converting anything:

    $PY -I -m unittest discover -s scripts/coreml -p 'test_*.py'
"""
import json
import tempfile
import types
import unittest
from pathlib import Path

import torch

import coderank_loader
import qwen3_loader
from fetch import sha256, verify
from models import DEFAULT, MODELS, description_path, named


class NamedModel(unittest.TestCase):
    def test_without_the_flag_it_is_coderankembed(self):
        self.assertEqual(named(["dir", "out"]), (MODELS[DEFAULT], ["dir", "out"]))
        self.assertEqual(MODELS[DEFAULT].id, "coderankembed-3c4b608")

    def test_a_named_model_is_taken_and_its_flag_dropped(self):
        self.assertEqual(named(["--model", "qwen3-embedding-0.6b", "dir"]), (MODELS["qwen3-embedding-0.6b"], ["dir"]))

    def test_an_unknown_or_missing_name_is_refused(self):
        for argv in (["--model", "bge"], ["--model"]):
            with self.assertRaises(SystemExit):
                named(argv)

    def test_each_model_s_loader_and_description(self):
        for model in MODELS.values():
            description = json.loads(model.description())
            self.assertEqual(description, {"id": model.id, "dims": model.dims, "query_prefix": model.query_prefix})
        self.assertEqual(MODELS["coderankembed"].query_prefix, coderank_loader.QUERY_PREFIX)
        self.assertTrue(MODELS["papr-embed-code-1-0.6b"].query_prefix.endswith("\nQuery:"))


class DescriptionPath(unittest.TestCase):
    def test_only_mlpackage_is_dropped_so_a_dotted_name_stays_whole(self):
        cases = {
            "out/qwen3-0.6b.mlpackage": "out/qwen3-0.6b.json",
            "out/qwen3-0.6b": "out/qwen3-0.6b.json",
            "out/CodeRankEmbed.mlpackage": "out/CodeRankEmbed.json",
            "out/model": "out/model.json",
            "out/model.v2.mlpackage": "out/model.v2.json",
        }
        for given, expected in cases.items():
            self.assertEqual(description_path(Path(given)), Path(expected), given)


class Verify(unittest.TestCase):
    def test_a_matching_file_passes_and_another_fails(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "model.safetensors"
            path.write_bytes(b"weights")
            verify(Path(folder), {"model.safetensors": sha256(path)})
            with self.assertRaises(SystemExit):
                verify(Path(folder), {"model.safetensors": "0" * 64})


class Qwen3(unittest.TestCase):
    def test_the_fp16_safe_norm_is_rms_norm(self):
        norm = types.SimpleNamespace(weight=torch.linspace(0.5, 2, 8), variance_epsilon=1e-6)
        x = torch.randn(2, 3, 8) * 3000
        rms = norm.weight * x / torch.sqrt((x * x).mean(-1, keepdim=True) + norm.variance_epsilon)
        torch.testing.assert_close(qwen3_loader._rms_norm_in_fp16_range(norm, x), rms, rtol=1e-4, atol=1e-4)

    def test_the_vector_is_the_last_real_token_s_at_unit_length(self):
        class Echo(torch.nn.Module):  # hidden state of a token: its id, then 0, then 1
            def forward(self, input_ids):
                ids = input_ids[0].float()
                hidden = torch.stack([ids, torch.zeros_like(ids), torch.ones_like(ids)], -1)
                return types.SimpleNamespace(last_hidden_state=hidden.unsqueeze(0))

        embedder = qwen3_loader.LastTokenEmbedder(Echo())
        ids = torch.tensor([[5, 7, 3, 0, 0]])
        mask = torch.tensor([[1, 1, 1, 0, 0]])
        torch.testing.assert_close(embedder(ids, mask), torch.tensor([[3.0, 0.0, 1.0]]) / 10 ** 0.5)
        full = torch.tensor([[1, 1, 1, 1, 1]])
        torch.testing.assert_close(embedder(ids, full), torch.tensor([[0.0, 0.0, 1.0]]))

    def test_a_pickle_beside_the_weights_is_refused(self):
        for name in ("pytorch_model.bin", "model.pt"):
            with tempfile.TemporaryDirectory() as folder:
                (Path(folder) / name).write_bytes(b"")
                with self.assertRaises(SystemExit):
                    qwen3_loader.load(Path(folder))


if __name__ == "__main__":
    unittest.main()
