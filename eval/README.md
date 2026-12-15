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
  (default `eval`); `--split tune|held|all` (default `all`);
  `--questions <file>` asks another file of that folder instead, such as
  `identifier_questions.jsonl`.
- **`identifier_questions.jsonl`**: 30 questions that do name the code
  (10 per language, all `held`, `difficulty` `identifier`), the case
  `questions.jsonl` avoids by design and where the words of the files
  count most. Drawn at random (seed 12) from the corpora's definitions
  outside tests whose name has two words or more and is defined once,
  none an answer of `questions.jsonl`; each query is the name's words
  (`MultipartStream` is `multipart stream`). Written, and committed,
  before any change to the ranking was measured on them (#12).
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

Measured 2026-12-15, the ranking of #12 (`WEIGHTS` chunk 0.5, file 1;
short chunks lose 1), CodeRankEmbed on the Neural Engine of an
Apple-silicon Mac. A row per corpus, then per language (bold), then every
question.

| group | split | n | first | in ten | MRR | cosine first | cosine in ten | cosine MRR |
|---|---|--:|--:|--:|--:|--:|--:|--:|
| codeglance | tune | 10 | 40% | 90% | 0.61 | 70% | 80% | 0.75 |
| codeglance | held | 10 | 40% | 90% | 0.60 | 40% | 90% | 0.58 |
| codeglance | all | 20 | 40% | 90% | 0.61 | 55% | 85% | 0.67 |
| httpx | tune | 20 | 45% | 80% | 0.61 | 50% | 90% | 0.63 |
| httpx | held | 20 | 55% | 95% | 0.66 | 55% | 85% | 0.66 |
| httpx | all | 40 | 50% | 88% | 0.64 | 52% | 88% | 0.65 |
| ripgrep | tune | 10 | 40% | 70% | 0.49 | 20% | 80% | 0.39 |
| ripgrep | held | 10 | 30% | 70% | 0.41 | 30% | 60% | 0.35 |
| ripgrep | all | 20 | 35% | 70% | 0.45 | 25% | 70% | 0.37 |
| zod | tune | 20 | 40% | 70% | 0.49 | 45% | 65% | 0.50 |
| zod | held | 20 | 50% | 80% | 0.59 | 45% | 90% | 0.57 |
| zod | all | 40 | 45% | 75% | 0.54 | 45% | 78% | 0.54 |
| **python** | tune | 20 | 45% | 80% | 0.61 | 50% | 90% | 0.63 |
| **python** | held | 20 | 55% | 95% | 0.66 | 55% | 85% | 0.66 |
| **python** | all | 40 | 50% | 88% | 0.64 | 52% | 88% | 0.65 |
| **rust** | tune | 20 | 40% | 80% | 0.55 | 45% | 80% | 0.57 |
| **rust** | held | 20 | 35% | 80% | 0.51 | 35% | 75% | 0.47 |
| **rust** | all | 40 | 38% | 80% | 0.53 | 40% | 78% | 0.52 |
| **typescript** | tune | 20 | 40% | 70% | 0.49 | 45% | 65% | 0.50 |
| **typescript** | held | 20 | 50% | 80% | 0.59 | 45% | 90% | 0.57 |
| **typescript** | all | 40 | 45% | 75% | 0.54 | 45% | 78% | 0.54 |
| **all** | tune | 60 | 42% | 77% | 0.55 | 47% | 78% | 0.57 |
| **all** | held | 60 | 47% | 85% | 0.59 | 45% | 83% | 0.56 |
| **all** | all | 120 | 44% | 81% | 0.57 | 46% | 81% | 0.57 |

Indexing from an empty cache (embedding every file): codeglance 361 files,
5157 chunks, 48.5 s; ripgrep 105 files, 4026 chunks, 28.7 s; httpx 60
files, 1188 chunks, 8.3 s; zod 528 files, 4752 chunks, 31.1 s; about 2 min
for the whole run. With the cache filled, the run takes 12 s.

### Before and after #12

The formula of 0.9.1 (chunk 1, file 2, short chunks lose 2) against the
one above, first / in ten / MRR, and the cosine alone, which #12 did not
change:

| language | split | 0.9.1 | #12 | cosine |
|---|---|---|---|---|
| python | tune | 40% / 80% / 0.55 | 45% / 80% / 0.61 | 50% / 90% / 0.63 |
| rust | tune | 30% / 85% / 0.48 | 40% / 80% / 0.55 | 45% / 80% / 0.57 |
| typescript | tune | 45% / 55% / 0.46 | 40% / 70% / 0.49 | 45% / 65% / 0.50 |
| **all** | tune | 38% / 73% / 0.50 | 42% / 77% / 0.55 | 47% / 78% / 0.57 |
| python | held | 55% / 85% / 0.65 | 55% / 95% / 0.66 | 55% / 85% / 0.66 |
| rust | held | 30% / 75% / 0.43 | 35% / 80% / 0.51 | 35% / 75% / 0.47 |
| typescript | held | 40% / 85% / 0.53 | 50% / 80% / 0.59 | 45% / 90% / 0.57 |
| **all** | held | 42% / 82% / 0.53 | 47% / 85% / 0.59 | 45% / 83% / 0.56 |

And on `identifier_questions.jsonl` (all held, `--questions`):

| language | n | 0.9.1 | #12 | cosine |
|---|--:|---|---|---|
| python | 10 | 80% / 90% / 0.85 | 90% / 100% / 0.95 | 90% / 100% / 0.95 |
| rust | 10 | 80% / 100% / 0.87 | 70% / 100% / 0.83 | 60% / 90% / 0.75 |
| typescript | 10 | 40% / 60% / 0.45 | 30% / 80% / 0.45 | 40% / 90% / 0.56 |
| **all** | 30 | 67% / 83% / 0.72 | 63% / 93% / 0.74 | 63% / 93% / 0.75 |

### How #12 was tuned

Every chunk's signals were written out for every question once
(cosine, both BM25 scores, test or not, lines), and the formula replayed
on them offline; the replay matched `codeglance eval` on every question
of both arms. Everything below was read on `tune`; `held` and the
identifier questions were each run once, on the candidates chosen.

- **The file's words at weight 2 bury answers.** BM25 of the file is a
  share of the best file's, and every chunk of that file gains it whole:
  the best-matching file's chunks, related or not, gained 2 standard
  deviations of the cosine and filled the top ten (six of the first eight
  for the question about `CacheDir` were `doctor/cache.rs`; seven of zod's
  `compile.ts` came above `optionalKeys`). The answer is often in a file of many small helpers
  (`util.ts`, `_utils.py`, `hook/glob.rs`) that shares none or few of the
  question's words, as the set's questions avoid the answer's own words.
  Without the file's words 9 tune questions rose and 6 fell; with them at
  1, 7 rose and 3 fell.
- **The short-chunk demotion sinks constants and types that were asked
  for.** 48 of the 120 answers are a constant or a type; for those of a
  line or three (`MAX_URL_LENGTH`, `FIRST_THRESHOLD`, `MaybeAsync`) the
  cosine put them first by up to two standard deviations and a demotion
  of 2 took them out of first place, or the ten. At 1 a short chunk still
  ranks below code it about ties with.
- **The test demotion** moved 2 tune questions, both for the better, and
  stayed. **The chunk's words** about cancel out: without them 7 rose
  and 6 fell. Halved with the file's, to keep their 1:2 ratio.
- On these questions, which avoid the answer's names, the words help
  little: tune is best near the cosine alone. Their weight is held up by
  the identifier questions, where the 0.9.1 formula beat the cosine in
  Rust (80% first against 60%); the change keeps most of that (70%),
  gains in Python, and has 93% in the ten against 83%; TypeScript loses
  one first place (40% to 30%).
- Candidates, on tune (first / in ten / MRR): the file's words at 1,
  40% / 77% / 0.53; with short chunks losing 1, 40% / 78% / 0.54; and the
  chunk's words halved too, 42% / 77% / 0.55, kept: on held 47% / 85% /
  0.59 against the first two's 43% / 82% / 0.55 and 42% / 87% / 0.56 (the
  second below 0.9.1 in Python).
- **The 16 questions both arms miss** are not chunking misses: each
  answer has a chunk covering its line, which the cosine itself ranks
  11th to 1005th, so no weight brings them back. Two are a class
  (`Proxy` in httpx, `$ZodAsyncError` in zod) whose chunk is its header
  line alone, the methods being chunks of their own: the words that
  describe the type are not in the chunk a question has to find, a case
  for the chunker rather than the ranking.

On the TypeScript monorepo of [Search](../docs/search.md), 5 queries
that name the code and 5 that describe it, under both formulas from one
cache: the same answer first in all ten; the hits below it mostly the same,
reordered; one answer moved from third to fifth
(`dispatch when authenticated`, below two route guards and two
`ngxsOnInit`s).

What it says:

- **The model is not the weak part here.** The cosine alone puts the
  answer first for 46% of the questions and in the ten for 81%; the earlier
  measure on one TypeScript monorepo (in [Search](../docs/search.md)) had
  it at 19% and 47%. Fine-tuning it is not where the next gain is.
- **The formula is now at the cosine's level on held** (47% first and
  0.59 MRR against 45% and 0.56), at or above it in every language for
  first place and MRR; in the ten TypeScript is 80% against 90%. On tune
  it is still below (42% / 0.55 against 47% / 0.57): these questions
  avoid the answer's names by design, where the words help least, and the
  identifier questions are where they earn their weight.
- Next: the class whose chunk is its header line alone (above), and the
  TypeScript questions the formula has in the ten less often than the
  cosine.
