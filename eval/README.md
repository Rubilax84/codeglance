# The search evaluation set

[Back to the README](../README.md) · [Search](../docs/search.md)

For a separate check on Tenacity and UUID see the [independent set](independent/README.md).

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
- Next: the class whose chunk is its header line alone (above; done in
  #16, below), and the TypeScript questions the formula has in the ten
  less often than the cosine.

### A class is all its lines (#16)

Measured 2026-12-15, same machine and model, `CHUNKER_VERSION` 3: a
class's chunk is all its lines (cut at 4 KB) instead of its header
alone; an `impl` block or a module keeps its header. Diagnosed on `tune`
only; `held` and the identifier questions were each run once, at the end.

| language | split | #12 (header) | #16 (whole class) | cosine #12 | cosine #16 |
|---|---|---|---|---|---|
| python | tune | 45% / 80% / 0.61 | 55% / 80% / 0.68 | 50% / 90% / 0.63 | 60% / 90% / 0.70 |
| rust | tune | 40% / 80% / 0.55 | 40% / 80% / 0.55 | 45% / 80% / 0.57 | 45% / 80% / 0.57 |
| typescript | tune | 40% / 70% / 0.49 | 45% / 75% / 0.53 | 45% / 65% / 0.50 | 50% / 65% / 0.54 |
| **all** | tune | 42% / 77% / 0.55 | 47% / 78% / 0.59 | 47% / 78% / 0.57 | 52% / 78% / 0.60 |
| python | held | 55% / 95% / 0.66 | 50% / 100% / 0.65 | 55% / 85% / 0.66 | 50% / 85% / 0.63 |
| rust | held | 35% / 80% / 0.51 | 35% / 80% / 0.51 | 35% / 75% / 0.47 | 35% / 75% / 0.47 |
| typescript | held | 50% / 80% / 0.59 | 60% / 85% / 0.68 | 45% / 90% / 0.57 | 55% / 95% / 0.66 |
| **all** | held | 47% / 85% / 0.59 | 48% / 88% / 0.61 | 45% / 83% / 0.56 | 47% / 85% / 0.59 |

And on `identifier_questions.jsonl`:

| language | n | #12 | #16 | cosine #12 | cosine #16 |
|---|--:|---|---|---|---|
| python | 10 | 90% / 100% / 0.95 | 70% / 100% / 0.85 | 90% / 100% / 0.95 | 60% / 100% / 0.78 |
| rust | 10 | 70% / 100% / 0.83 | 70% / 100% / 0.83 | 60% / 90% / 0.75 | 60% / 90% / 0.75 |
| typescript | 10 | 30% / 80% / 0.45 | 30% / 80% / 0.45 | 40% / 90% / 0.56 | 40% / 90% / 0.56 |
| **all** | 30 | 63% / 93% / 0.74 | 57% / 93% / 0.71 | 63% / 93% / 0.75 | 53% / 93% / 0.70 |

- **The two classes of #12 are found**: `$ZodAsyncError` comes first
  under both arms, `Proxy` ninth (15th by the cosine; it was not in the
  ten before). On `tune` the same case: zod's `$ZodCyclicError` went from
  38th to first, httpx's `MockTransport` from 79th to 11th, `MultiDecoder`
  from 7th to first, `WSGITransport` from 34th to 14th.
- **The bar is not met in Python.** `held` loses one first place in
  Python (55% to 50%, MRR 0.66 to 0.65, while in the ten goes 95% to
  100%), and the identifier questions lose two (90% to 70%), in both arms:
  a whole class now competes with its own and other definitions for a
  question about one of them. `held` was not looked into, so as not to
  tune on it.
- **The ten `tune` answers both arms still miss** are not a chunking
  cause: each has a chunk covering its line, whole, with its comment
  (`path_named`, `_redirect_headers`, `check_symlink_loop`, `Match`,
  `getParsedType`, `compile`, `stringifyPrimitive`), and the cosine ranks
  it 13th to 479th. Two are near one: `StandardSchemaV1` is an interface
  whose describing members are in a namespace of the same name declared
  apart (TypeScript declaration merging), and `globalRegistry` is one line
  whose comment describes the field of another declaration above it.
- **Rust `impl` blocks stay headers**: an `impl` as all its lines repeated
  its methods and cost Rust a first place on `tune` (40% to 30%), and its
  header names nothing a question asks for (the type is its `struct`).
- A class's chunk now overlaps its methods' chunks. `codeglance similar`
  counts a change for a chunk only on its own lines, outside the chunks
  nested in it, so a change to a method probes the method alone, as
  before. In the evaluation no method question was answered by its class's
  chunk: the method's own chunk came above it every time.
- **Cost**: the number of chunks does not change (11,123 over the four
  corpora), nor the vectors on disk (25.9 MB); the counted words grow
  by 28 KB (5.11 to 5.14 MB). Embedding from an empty cache: 142 s before,
  132 s after (codeglance 54.2 to 47.5 s, ripgrep 36.0 to 34.8, httpx
  10.9 to 10.7, zod 41.4 to 38.9), within the noise of one machine (the
  same code again took 126 s, the variants tried on the way 147-166 s): a
  long class is one input of 512 tokens instead of 128, and classes are
  few beside functions and methods.

### Other models: Qwen3-Embedding-0.6B and papr-embed-code-1-0.6b (#17)

Measured 2026-12-15 on an Apple M5, the ranking of #12 and the chunks of
#16, each model in a cache of its own, from empty, back to back: the
three converted the same way (`scripts/coreml`, `--model`), FP16, the
same 128, 256 and 512 tokens on the Neural Engine. Both Qwen3 models
are 0.6B parameters and 1024 dimensions, Apache 2.0; papr's is
Qwen3-Embedding-0.6B fine-tuned for code search (its CoIR score, 77.2
against Qwen3's ~74.7 and CodeRankEmbed's 60.1, is self-reported, and
it trained on CoIR's train splits). A question gets the instruction both
were evaluated with on CoIR's question-to-code tasks (`Instruct: Given a
question about coding, retrieval code or passage that can solve user's
question\nQuery:`); code is embedded bare. Another benchmark was running
on the machine the whole time, so the times are slower than above (the
CodeRankEmbed run here took 154 s to embed what took 126-132 s before),
but all three ran under it.

First / in ten / MRR, the whole formula:

| language | split | CodeRankEmbed | Qwen3-Embedding-0.6B | papr-embed-code-1-0.6b |
|---|---|---|---|---|
| python | tune | 55% / 80% / 0.68 | 75% / 95% / 0.81 | 80% / 95% / 0.84 |
| rust | tune | 40% / 80% / 0.55 | 20% / 90% / 0.40 | 35% / 80% / 0.47 |
| typescript | tune | 45% / 75% / 0.53 | 30% / 65% / 0.40 | 25% / 65% / 0.39 |
| **all** | tune | 47% / 78% / 0.59 | 42% / 83% / 0.54 | 47% / 80% / 0.57 |
| python | held | 50% / 100% / 0.65 | 75% / 100% / 0.82 | 70% / 100% / 0.80 |
| rust | held | 35% / 80% / 0.51 | 15% / 65% / 0.31 | 10% / 75% / 0.29 |
| typescript | held | 60% / 85% / 0.68 | 40% / 80% / 0.55 | 45% / 85% / 0.61 |
| **all** | held | 48% / 88% / 0.61 | 43% / 82% / 0.56 | 42% / 87% / 0.57 |

The cosine alone:

| language | split | CodeRankEmbed | Qwen3-Embedding-0.6B | papr-embed-code-1-0.6b |
|---|---|---|---|---|
| python | tune | 60% / 90% / 0.70 | 65% / 100% / 0.76 | 65% / 95% / 0.76 |
| rust | tune | 45% / 80% / 0.57 | 25% / 85% / 0.41 | 40% / 80% / 0.50 |
| typescript | tune | 50% / 65% / 0.54 | 20% / 50% / 0.33 | 25% / 65% / 0.36 |
| **all** | tune | 52% / 78% / 0.60 | 37% / 78% / 0.50 | 43% / 80% / 0.54 |
| python | held | 50% / 85% / 0.63 | 65% / 95% / 0.76 | 60% / 95% / 0.71 |
| rust | held | 35% / 75% / 0.47 | 15% / 60% / 0.29 | 15% / 70% / 0.28 |
| typescript | held | 55% / 95% / 0.66 | 30% / 85% / 0.47 | 35% / 90% / 0.54 |
| **all** | held | 47% / 85% / 0.59 | 37% / 80% / 0.51 | 37% / 85% / 0.51 |

`identifier_questions.jsonl`, formula, then cosine:

| language | n | CodeRankEmbed | Qwen3 | papr | cosine CodeRankEmbed | cosine Qwen3 | cosine papr |
|---|--:|---|---|---|---|---|---|
| python | 10 | 70% / 100% / 0.85 | 80% / 100% / 0.88 | 50% / 100% / 0.72 | 60% / 100% / 0.78 | 70% / 100% / 0.78 | 60% / 100% / 0.71 |
| rust | 10 | 70% / 100% / 0.83 | 60% / 100% / 0.77 | 80% / 100% / 0.88 | 60% / 90% / 0.75 | 50% / 90% / 0.61 | 60% / 100% / 0.70 |
| typescript | 10 | 30% / 80% / 0.45 | 20% / 70% / 0.34 | 20% / 80% / 0.36 | 40% / 90% / 0.56 | 20% / 90% / 0.39 | 30% / 100% / 0.51 |
| **all** | 30 | 57% / 93% / 0.71 | 53% / 90% / 0.66 | 50% / 93% / 0.66 | 53% / 93% / 0.70 | 47% / 93% / 0.60 | 50% / 100% / 0.64 |

Cost (indexing from an empty cache, seconds: codeglance / ripgrep /
httpx / zod; query: one `codeglance search` on httpx, the process
included, median of 20; per chunk: the model alone on the Neural Engine,
`placement.py`, 128 / 256 / 512 tokens):

| | CodeRankEmbed | Qwen3-Embedding-0.6B | papr-embed-code-1-0.6b |
|---|---|---|---|
| index, s | 62 / 36 / 18 / 38 (154) | 181 / 129 / 39 / 145 (494) | 173 / 139 / 49 / 176 (536) |
| vectors on disk, 4 corpora | 25.9 MB | 33.9 MB | 33.9 MB |
| `codeglance search`, median | 0.18 s | 0.88 s | 0.85 s |
| per chunk, ms | 4.3 / 7.9 / 19.4 | 19.1 / 36.5 / 96.2 | 29.3 / 36.1 / 95.7 |
| model on disk (`.mlpackage`, and again as `.mlmodelc`) | 263 MB | 1.1 GB | 1.1 GB |
| memory, eval from empty (max RSS / peak footprint) | 206 MB / 42 MB | 1.43 GB / 169 MB | 1.47 GB (warm-up) / 153 MB |

(papr's run was stopped once in zod and resumed from its cache; its zod
time is a second run from an empty zod cache.)

What it says:

- **Neither is worth the switch.** Over all 120 questions CodeRankEmbed
  is first on both arms (formula 48% / 83% / 0.60 against 42% / 82% /
  0.55 and 44% / 83% / 0.57; cosine 49% / 82% / 0.60 against 37% / 79% /
  0.50 and 40% / 82% / 0.53), and on the identifier questions too, at a
  quarter of the size, a third of the indexing time and a fifth of the
  time per query.
- **It is not the formula's fault.** The weights of #12 were tuned on
  CodeRankEmbed's scores, but the Qwen3 models lose on the cosine alone
  by more than on the formula: the words of the formula make up part of
  their loss, not cause it.
- **Python is where they win, and by much**: 75% first against 50-55%,
  98% in the ten, on both splits and both arms. **Rust and TypeScript are
  where they lose**: Rust 15-20% first against 35-40%, TypeScript 25-45%
  against 45-60%; the answer is mostly still in the ten, ranked 2nd to
  9th behind code of the same shape. Why was not looked into (that would
  be tuning on `held`); public code-search training sets lean to Python,
  which would fit.
- **The instruction moves papr, but not past CodeRankEmbed.** Probed on
  `tune` only, with papr's code vectors kept (the instruction goes on the
  question alone): the instruction papr's Core ML card uses
  (`Given a code search query about a repository, retrieve the source
  code file that must be read or edited`) gave 52% / 85% / 0.60 (cosine
  47% / 82% / 0.57), none at all 47% / 82% / 0.56. Measured once on
  `held` with that instruction: 45% / 88% / 0.59 (cosine 43% / 87% /
  0.56), and 57% / 93% / 0.69 on the identifier questions: level with
  CodeRankEmbed at best, at four times the cost. The descriptions of the
  converted models keep the CoIR instruction above, the one measured from
  the start.
- **For a fine-tune (#18), CodeRankEmbed stays the base**: it leads here,
  and at 137M parameters a fine-tune is a quarter of the work and
  memory. papr-embed-code-1-0.6b would be the base only if Python alone
  mattered.

## Candidate audit and header reranking

Use `eval --audit K` to inspect the first 20 candidates and experiment with
reordering the first K (10 through 20). This mode writes a JSON array.
The model, pinned checkouts and cache setup are the same as for `eval`.
Keep reports outside the corpora. They contain evaluation questions,
symbol names, paths and rendered results. They contain no source bodies.

```sh
for k in 10 20; do
  codeglance eval --corpora ~/eval-corpora --cache ~/eval-cache \
    --split tune --audit "$k" > "target/tune-$k.json"
done
python3 bench/audit_search.py target/tune-10.json target/tune-20.json
```

Choose a single K on tune before running the held split. Use the same K
with `--questions identifier_questions.jsonl` for the separate name set.
Each row includes the first matching rank within 20 (`rank20`), top-ten
ranks before and after the experiment (`before`, `after`), and every
candidate's span, score and answer coverage. A null rank means outside
that cutoff. Search truncates directly by chunk rank without file grouping.
The summary flags multiple answer labels and multiple covering spans for
manual review. Neither flag alone proves ambiguity.

The experiment scores the leading comments and first declaration line
with BM25 among the K candidates, reading up to 24 lines of 512 characters
each. It adds up to 0.5 to the original score in proportion to the best
header BM25 and keeps the original order on ties. This approximation
can miss multiline signatures and Python docstrings. It uses no additional
model calls. Only the audit performs this step.

### Local comparison

The baseline used revision `3bd29e7` with the default CodeRankEmbed model
and the four pinned corpora. The debug build reused the local vector cache.
All rows below are paired on the same candidates.

| Questions | K | First before → after | In ten before → after | MRR before → after | In twenty |
|---|---:|---:|---:|---:|---:|
| Tune | 10 | 35 → 34 | 51 → 51 | .661 → .643 | 52/60 |
| Tune | 20 | 35 → 34 | 51 → 50 | .661 → .641 | 52/60 |
| Held | 10 | 32 → 30 | 55 → 55 | .645 → .619 | 57/60 |
| Names | 10 | 22 → 22 | 29 → 29 | .816 → .828 | 29/30 |

K = 10 kept more top-ten answers on tune. On held it won zero first
places and lost two (exact two-sided McNemar p = .5). This run gives no
evidence of a gain, so normal search retains its existing order.

Of 120 descriptions, 67 answers were first, 39 were at ranks 2–10,
three at 11–20 and 11 outside the first 20. Even a perfect reorder of 20
could reach only 109/120 on this set. Of the seven name answers at 2–10,
two moved up without reaching first. One name answer remained outside 20.

On held, fetching 20 took 132 ms median and 176 ms p95. Header reranking
added 1.5 ms median and 5.7 ms p95. These are single-run local timings,
excluding initial indexing. Counting each rendered result independently
with js-tiktoken 1.0.21 and o200k_base gave 14,355 tokens in both orders
for the 60 held questions. This measures response text only. Follow-up
reads and total agent costs were outside the experiment.

### Semantic header comparison

Add `--semantic` to `eval --audit K` to embed the same headers with the
search model. The experiment embeds the question again, then each header
as code. It scales the lowest to highest cosine in the candidate set to
a bonus from 0 to 0.5. Equal cosines leave the order unchanged. The
reported rerank time includes that second query embedding. No header
vectors are persisted.

With the same four corpora, CodeRankEmbed and cached source vectors, both
K = 10 and K = 20 improved tune firsts from 35 to 36 of 60. Both kept
51 answers in ten. The smaller K added 53 ms median versus 98 ms in this
debug run, so only K = 10 went to the held and name sets.

| Set | First before → after | In ten | MRR before → after | Extra p50 / p95 |
|---|---:|---:|---:|---:|
| Held | 32 → 31 | 55/60 | .645 → .638 | 51 / 78 ms |
| Names | 22 → 21 | 29/30 | .816 → .808 | 51 / 111 ms |

Both comparisons had zero first-place wins and one loss. Rendered token
totals with o200k_base were unchanged at 14,355 and 7,441. The experiment
remains confined to evaluation.

### Linked ranking evaluation against e242336

The baseline missed first place 46 times on 120 questions. Of those,
12 answers ranked second or third, 20 ranked fourth through tenth, and
14 were absent from the ten. A reranker alone cannot recover those 14.

| Corpus | First before | Places 2–3 | Places 4–10 | Outside ten | First after |
|---|---:|---:|---:|---:|---:|
| codeglance | 13 | 4 | 1 | 2 | 13 |
| httpx | 29 | 3 | 7 | 1 | 29 |
| ripgrep | 8 | 2 | 6 | 4 | 10 |
| zod | 24 | 3 | 6 | 7 | 24 |

Inspecting the 19 tune misses with `--split tune --audit 10` showed
cases where a helper beat the function using it and constants beat
their shared owner. The first experiment also promoted a test and a
caller matching a short word. Excluding test uses and requiring longer
terms for caller promotion removed both losses.

On the same pinned corpora the final change moved two ripgrep answers
from places 2 and 4 to first. Tune went from 41 to 43 of 60. Held stayed
at 33 of 60 and name queries at 22 of 30. Only aggregate held results
were examined. Overall MRR rose from 0.6847 to 0.6951 and top ten stayed
at 106 of 120. Both wins were on tune, so the experiment provides no
evidence of a gain on unseen queries. Reproduce with the ordinary JSON
evaluation above, then repeat with `--questions identifier_questions.jsonl`.

### Candidate expansion against 1981801

For natural-language requests the second pass considers up to 64 hits.
An experiment reranking the entire pool lost two first places on the
held split. The final version keeps the existing first three locations
and uses extra evidence to recover candidates for the rest of the ten.

| Set | First before and after | Top ten before | Top ten after | MRR before | MRR after |
|---|---:|---:|---:|---:|---:|
| All descriptions | 76/120 | 106 | 109 | 0.6951 | 0.6986 |
| Tune | 43/60 | 51 | 54 | 0.7366 | 0.7436 |
| Held | 33/60 | 55 | 55 | 0.6537 | 0.6537 |
| ripgrep | 10/20 | 16 | 16 | 0.5671 | 0.5646 |
| Identifier questions | 22/30 | 29 | 29 | 0.8159 | 0.8159 |

The gains came from one httpx and two zod tune questions. Three other
tune answers moved down within the ten, from 7 to 9, 4 to 5 and 8 to 9.
No previously retrieved answer left the ten. Only aggregate held scores
were inspected, and the design changed after seeing those scores.
These results do not establish an improvement on new workloads.
