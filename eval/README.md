# The search evaluation set

[Back to the README](../README.md) · [Search](../docs/search.md)

How well `search_code` finds code, measured the same way every time: 120
plain-language questions about four public repositories, each pinned to a
commit, and a command that puts every question to the very search
`search_code` runs and scores where the answer came.

- **`questions.jsonl`**: one question a line. `q` is the phrase; `file`,
  `symbol` (`Type.method` for a method) and `line` are the definition
  that answers it, `also` others that answer it as well. `split` is
  `tune` (may be looked at while tuning the ranking) or `held` (never:
  only measured). `kind` and `difficulty` are for the reader. The
  questions were written by someone who had not seen the ranking formula,
  in words of their own rather than the symbol's: a question that repeats
  the identifier would measure grep.
- **`corpora.toml`**: the repositories, by name, language, URL and full
  commit id: codeglance itself and ripgrep (Rust, 20 + 20 questions),
  httpx (Python, 40), zod (TypeScript, 40).

## Fetching the corpora

`codeglance eval` never downloads anything. Clone each corpus yourself
into one folder, at the commit `corpora.toml` pins:

```sh
mkdir -p ~/eval-corpora && cd ~/eval-corpora
git clone https://github.com/Rubilax84/codeglance codeglance
git -C codeglance checkout d67288dc147d231e73e40ed5a91ccd11120af419
git clone https://github.com/BurntSushi/ripgrep ripgrep
git -C ripgrep checkout 3e85c6c148fdce38a99ceeb9d2780dc7b03b4a4f
git clone https://github.com/encode/httpx httpx
git -C httpx checkout e347fb5e93b91f7cf63a575f595f33db8d90fe20
git clone https://github.com/colinhacks/zod zod
git -C zod checkout e3309646b9165cffa3e0af305d9c01f6167bc2da
```

A corpus at another commit, with a changed or an untracked file, or not a
repository of its own is refused, and the error names the command that
fixes it.

## Running it

Needs the model (macOS, `codeglance model`). From this repository:

```sh
codeglance eval --corpora ~/eval-corpora --cache ~/eval-cache            # table
codeglance eval --corpora ~/eval-corpora --cache ~/eval-cache --split held
codeglance eval --corpora ~/eval-corpora --cache ~/eval-cache --json     # + every question's places
```

- `--set <dir>` is the folder of `corpora.toml` and `questions.jsonl`
  (default `eval`); `--split tune|held|all` (default `all`).
- `--cache <dir>` keeps the corpora's outlines, word counts and vectors
  in a folder of their own, so an evaluation never fills the cache of your
  repositories; a second run reuses them and takes seconds.
- Each corpus is indexed first (progress on stderr); every question is
  then asked twice: under the **whole formula** (`WEIGHTS`: cosine as a
  standard score, plus BM25 of the chunk and of its file, less the
  demotions of tests and short chunks) and under the **cosine alone**
  (`COSINE_ALONE`: the chunks in the order of their cosine with the
  question, nothing else). Same code path, only the weights differ.
- A question's place is that of the first of the ten hits in the
  answer's file whose lines cover the answer's `line` (any `also`
  counts), however the hit names its chunk. **first**: answered at place 1;
  **in ten**: within the ten; **MRR**: the mean of 1/place, 0 when not in
  the ten.
- The command only reads the folders it is given; a question's text is
  embedded and split into words, never run.

## Results

Measured 2026-12-15, codeglance d67288d (the ranking of 0.9.1), CodeRankEmbed
on the Neural Engine of an Apple-silicon Mac. A row per corpus, then per
language (bold), then every question.

| group | split | n | first | in ten | MRR | cosine first | cosine in ten | cosine MRR |
|---|---|--:|--:|--:|--:|--:|--:|--:|
| codeglance | tune | 10 | 20% | 90% | 0.47 | 70% | 80% | 0.75 |
| codeglance | held | 10 | 30% | 90% | 0.46 | 40% | 90% | 0.58 |
| codeglance | all | 20 | 25% | 90% | 0.47 | 55% | 85% | 0.67 |
| httpx | tune | 20 | 40% | 80% | 0.55 | 50% | 90% | 0.63 |
| httpx | held | 20 | 55% | 85% | 0.65 | 55% | 85% | 0.66 |
| httpx | all | 40 | 48% | 82% | 0.60 | 52% | 88% | 0.65 |
| ripgrep | tune | 10 | 40% | 80% | 0.50 | 20% | 80% | 0.39 |
| ripgrep | held | 10 | 30% | 60% | 0.39 | 30% | 60% | 0.35 |
| ripgrep | all | 20 | 35% | 70% | 0.45 | 25% | 70% | 0.37 |
| zod | tune | 20 | 45% | 55% | 0.46 | 45% | 65% | 0.50 |
| zod | held | 20 | 40% | 85% | 0.53 | 45% | 90% | 0.57 |
| zod | all | 40 | 42% | 70% | 0.50 | 45% | 78% | 0.54 |
| **python** | tune | 20 | 40% | 80% | 0.55 | 50% | 90% | 0.63 |
| **python** | held | 20 | 55% | 85% | 0.65 | 55% | 85% | 0.66 |
| **python** | all | 40 | 48% | 82% | 0.60 | 52% | 88% | 0.65 |
| **rust** | tune | 20 | 30% | 85% | 0.48 | 45% | 80% | 0.57 |
| **rust** | held | 20 | 30% | 75% | 0.43 | 35% | 75% | 0.47 |
| **rust** | all | 40 | 30% | 80% | 0.46 | 40% | 78% | 0.52 |
| **typescript** | tune | 20 | 45% | 55% | 0.46 | 45% | 65% | 0.50 |
| **typescript** | held | 20 | 40% | 85% | 0.53 | 45% | 90% | 0.57 |
| **typescript** | all | 40 | 42% | 70% | 0.50 | 45% | 78% | 0.54 |
| **all** | tune | 60 | 38% | 73% | 0.50 | 47% | 78% | 0.57 |
| **all** | held | 60 | 42% | 82% | 0.53 | 45% | 83% | 0.56 |
| **all** | all | 120 | 40% | 78% | 0.52 | 46% | 81% | 0.57 |

Indexing from an empty cache (embedding every file): codeglance 361 files,
5157 chunks, 48.5 s; ripgrep 105 files, 4026 chunks, 28.7 s; httpx 60
files, 1188 chunks, 8.3 s; zod 528 files, 4752 chunks, 31.1 s; about 2 min
for the whole run. With the cache filled, the run takes 12 s.

What it says:

- **The model is not the weak part here.** The cosine alone puts the
  answer first for 46% of the questions and in the ten for 81%; the earlier
  measure on one TypeScript monorepo (in [Search](../docs/search.md)) had
  it at 19% and 47%. Fine-tuning it is not where the next gain is.
- **The formula does not beat the cosine on this set**: 40% first and 78%
  in the ten against 46% and 81%; of 120 questions the cosine places 29
  better and the formula 26. It gains on ripgrep (35% first against 25%)
  and loses most on codeglance's own questions (25% against 55%). These
  questions avoid the answer's own words by design, which is where BM25
  helps least.
- Tune and held agree (38% / 42% first under the formula), so the held
  half shows no sign of a ranking fitted to the tune half.
- Next: tune the weights of the file's words and the demotions on the
  `tune` split, read the misses (`--json`), and check every change on
  `held` before keeping it.
