# Independent retrieval check

These 20 English questions cover two repositories outside the main
120-question retrieval set. The projects and pins come from the replay
bench. The questions were written from their source before the first
run. All use the held split. Keep the labels out of ranking code and
evaluate changes against the whole set. The questions have one labeled
location each, so other useful implementations may go uncredited.

From the checkout, with the search model installed, prepare new empty
directories under the ignored build folder and fetch the pinned sources.

```sh
mkdir -p target/corpora
git init -q target/corpora/tenacity
git -C target/corpora/tenacity fetch --depth 1 https://github.com/jd/tenacity.git 72a0d432ffbd14ef7f5d8d41798a3c296db53cfd
git -C target/corpora/tenacity checkout --detach FETCH_HEAD
git init -q target/corpora/uuid
git -C target/corpora/uuid fetch --depth 1 https://github.com/uuidjs/uuid.git 4337511b5539394296d45d1ce3e07daa51ce968a
git -C target/corpora/uuid checkout --detach FETCH_HEAD
codeglance eval --set eval/independent --corpora target/corpora --cache target/independent-cache
```

The baseline at d5380d4 and the task-context build returned identical
ranks for all 20 questions. Overall MRR was 0.5613.

| Repository | Top 1 | Top 10 |
|---|---:|---:|
| Tenacity (Python) | 4/10 | 7/10 |
| UUID (TypeScript) | 4/10 | 10/10 |
| Total | 8/20 | 17/20 |

This small set tests retrieval only. It does not estimate coding success
or the value of the extra source excerpts.
