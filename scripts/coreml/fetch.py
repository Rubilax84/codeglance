"""Downloads a model at its pinned revision and checks every file that runs or holds weights.

    fetch.py [--model NAME] FOLDER      (models.py lists the names; CodeRankEmbed by default)
"""
import hashlib
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))  # run with -I: the scripts, never the current folder
from models import named  # noqa: E402


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as file:
        for chunk in iter(lambda: file.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def verify(model_dir: Path, expected: dict) -> None:
    for name, want in expected.items():
        got = sha256(model_dir / name)
        if got != want:
            raise SystemExit(f"FAIL: {name} has sha256 {got}, expected {want}")
    print("FETCH OK")


if __name__ == "__main__":
    from huggingface_hub import snapshot_download

    model, (target,) = named(sys.argv[1:])
    target = Path(target)
    snapshot_download(model.repo, revision=model.revision, local_dir=target, allow_patterns=list(model.files))
    verify(target, model.sha256)
