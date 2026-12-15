# Replay bench, search-set trial, 2026-12-15 (#14)

Two search tasks, each run on Sonnet ($5 cap) and Haiku ($2 cap), with
codeglance on and off: 8 runs, $1.09. s-rg-stats-bytes is a bug fix (a
statistic in ripgrep's summary counts the wrong number of bytes), and
s-hono-proto-param is a contract change (route parameters named like
Object.prototype members, across the router implementations). The
LayerFlow half of the trial (8 runs, $2.33) is kept outside this
repository with its tasks.

- **No isolation problem** in any run.
- **The agent never called a codeglance tool in an edit task** (0 calls
  in all four on-arm runs). The arms differed only by the hooks.
- **s-hono-proto-param on Haiku, on arm, hit the 30-minute timeout.** It
  had finished its answer at 5 minutes, but it had started a vitest
  suite in the background. When the suite ended, the run woke and
  reported four more times, until `claude -p` was killed at the
  timeout. Its cost, $0.144, is the run's real total, since claude
  reports cost as a running total. The bench used to keep only the last
  report, so turns, time and tokens covered only that last report; it
  now sums them over all reports, and the report marks a killed run
  `timeout`.
- **Tests**: rg-stats-bytes passed in all four runs. hono-proto-param
  passed only on Sonnet with codeglance on.

8 runs, $1.09 in total. `*` marks tests that pass at the parent too.

## On vs off, all tasks

| measure | pairs | median on | median off | ratio on/off | 95% interval |
|---|---|---|---|---|---|
| read tokens before 1st edit | 4 | 6,178 | 5,338 | 1.16 | 0.82-1.78 |
| turns before 1st edit | 4 | 5.000 | 5.500 | 1.07 | 0.71-1.50 |
| read tokens, whole run | 4 | 7,104 | 8,290 | 0.96 | 0.57-1.12 |
| turns to 1st relevant file | 4 | 1.500 | 2.000 | 0.87 | 0.67-1.33 |
| read tokens before 1st relevant file | 4 | 954 | 1,930 | 0.40 | 0.23-1.41 |
| re-reads | 4 | 0.500 | 1.000 | 0.89 | 0.50-1.00 |
| cost USD | 4 | 0.135 | 0.144 | 0.98 | 0.91-1.09 |
| output tokens | 4 | 10,000 | 12,110 | 0.82 | 0.53-1.00 |
| tests passed (discriminating tasks) | 4 | 3 | 2 | - | - |
| line F1 (median; on-off median +0.108) | 4 | 0.332 | 0.196 | - | - |

## codeglance use and spirals

On arm: 0 codeglance calls of 118 tool calls (0%); 0 of 4 runs used it at least once.

| arm | repeat | dead ends | adrift | refused reads |
|---|---|---|---|---|
| on | 3 | 0 | 2 | 1 |
| off | 2 | 0 | 0 | 2 |

## On vs off, model haiku

| measure | pairs | median on | median off | ratio on/off | 95% interval |
|---|---|---|---|---|---|
| read tokens before 1st edit | 2 | 7,366 | 7,814 | 0.98 | 0.82-1.18 |
| turns before 1st edit | 2 | 6.000 | 5.500 | 1.07 | 1.00-1.14 |
| read tokens, whole run | 2 | 12,391 | 12,306 | 0.96 | 0.83-1.12 |
| turns to 1st relevant file | 2 | 1.500 | 2.000 | 0.87 | 0.75-1.00 |
| read tokens before 1st relevant file | 2 | 954 | 2,386 | 0.40 | 0.39-0.41 |
| re-reads | 2 | 1.500 | 2.000 | 0.89 | 0.80-1.00 |
| cost USD | 2 | 0.088 | 0.045 | 1.04 | 0.99-1.09 |
| output tokens | 2 | 25,860 | 27,386 | 0.91 | 0.83-1.00 |
| tests passed (discriminating tasks) | 2 | 1 | 1 | - | - |
| line F1 (median; on-off median +0.242) | 2 | 0.315 | 0.073 | - | - |

## On vs off, model sonnet

| measure | pairs | median on | median off | ratio on/off | 95% interval |
|---|---|---|---|---|---|
| read tokens before 1st edit | 2 | 5,007 | 3,768 | 1.42 | 1.13-1.78 |
| turns before 1st edit | 2 | 4.500 | 4.500 | 1.04 | 0.71-1.50 |
| read tokens, whole run | 2 | 5,218 | 6,394 | 0.80 | 0.57-1.12 |
| turns to 1st relevant file | 2 | 2.000 | 2.000 | 0.94 | 0.67-1.33 |
| read tokens before 1st relevant file | 2 | 1,149 | 1,708 | 0.57 | 0.23-1.41 |
| re-reads | 2 | 0.500 | 1.000 | 0.71 | 0.50-1.00 |
| cost USD | 2 | 0.168 | 0.246 | 0.94 | 0.91-0.96 |
| output tokens | 2 | 4,518 | 6,589 | 0.66 | 0.53-0.82 |
| tests passed (discriminating tasks) | 2 | 2 | 1 | - | - |
| line F1 (median; on-off median +0.021) | 2 | 0.358 | 0.337 | - | - |

## On vs off, repo kind large

| measure | pairs | median on | median off | ratio on/off | 95% interval |
|---|---|---|---|---|---|
| read tokens before 1st edit | 4 | 6,178 | 5,338 | 1.16 | 0.82-1.78 |
| turns before 1st edit | 4 | 5.000 | 5.500 | 1.07 | 0.71-1.50 |
| read tokens, whole run | 4 | 7,104 | 8,290 | 0.96 | 0.57-1.12 |
| turns to 1st relevant file | 4 | 1.500 | 2.000 | 0.87 | 0.67-1.33 |
| read tokens before 1st relevant file | 4 | 954 | 1,930 | 0.40 | 0.23-1.41 |
| re-reads | 4 | 0.500 | 1.000 | 0.89 | 0.50-1.00 |
| cost USD | 4 | 0.135 | 0.144 | 0.98 | 0.91-1.09 |
| output tokens | 4 | 10,000 | 12,110 | 0.82 | 0.53-1.00 |
| tests passed (discriminating tasks) | 4 | 3 | 2 | - | - |
| line F1 (median; on-off median +0.108) | 4 | 0.332 | 0.196 | - | - |

## On vs off, task type bug

| measure | pairs | median on | median off | ratio on/off | 95% interval |
|---|---|---|---|---|---|
| read tokens before 1st edit | 2 | 5,243 | 3,862 | 1.45 | 1.18-1.78 |
| turns before 1st edit | 2 | 6.000 | 4.500 | 1.31 | 1.14-1.50 |
| read tokens, whole run | 2 | 5,958 | 8,290 | 0.69 | 0.57-0.83 |
| turns to 1st relevant file | 2 | 2.500 | 2.500 | 1.00 | 0.75-1.33 |
| read tokens before 1st relevant file | 2 | 1,241 | 1,508 | 0.74 | 0.39-1.41 |
| re-reads | 2 | 0.000 | 0.500 | 0.71 | 0.50-1.00 |
| cost USD | 2 | 0.079 | 0.138 | 0.95 | 0.91-0.99 |
| output tokens | 2 | 8,699 | 11,602 | 0.66 | 0.53-0.83 |
| tests passed (discriminating tasks) | 2 | 2 | 2 | - | - |
| line F1 (median; on-off median +0.176) | 2 | 0.390 | 0.215 | - | - |

## On vs off, task type contract

| measure | pairs | median on | median off | ratio on/off | 95% interval |
|---|---|---|---|---|---|
| read tokens before 1st edit | 2 | 7,130 | 7,719 | 0.96 | 0.82-1.13 |
| turns before 1st edit | 2 | 4.500 | 5.500 | 0.85 | 0.71-1.00 |
| read tokens, whole run | 2 | 11,650 | 10,408 | 1.12 | 1.12-1.12 |
| turns to 1st relevant file | 2 | 1.000 | 1.500 | 0.82 | 0.67-1.00 |
| read tokens before 1st relevant file | 2 | 862 | 2,586 | 0.30 | 0.23-0.41 |
| re-reads | 2 | 2.000 | 2.500 | 0.89 | 0.80-1.00 |
| cost USD | 2 | 0.177 | 0.153 | 1.02 | 0.96-1.09 |
| output tokens | 2 | 21,678 | 22,373 | 0.90 | 0.82-1.00 |
| tests passed (discriminating tasks) | 2 | 1 | 0 | - | - |
| line F1 (median; on-off median +0.087) | 2 | 0.283 | 0.196 | - | - |

## Runs

| task | model | arm | cost $ | turns | s | out tok | read tok <1st edit | turns <1st edit | read tok total | turns to 1st relevant | re-reads | cg calls | refused | spirals r/d/a | tests / key | line F1 | files J | isolation problems |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| s-hono-proto-param | haiku | off | 0.051 | 50 | 229 | 37649 | 10195 | 5 | 15118 | 1 | 4 | 0 | 2 | 2/0/0 | False | 0.092 | 0.375 | 0 |
| s-hono-proto-param | haiku | on | 0.144 | 77 | 1800 timeout | 37538 | 8317 | 5 | 16937 | 1 | 3 | 0 | 1 | 3/0/2 | False | 0.267 | 0.833 | 0 |
| s-hono-proto-param | sonnet | off | 0.255 | 22 | 90 | 7097 | 5243 | 6 | 5699 | 2 | 1 | 0 | 0 | 0/0/0 | False | 0.300 | 1.000 | 0 |
| s-hono-proto-param | sonnet | on | 0.210 | 13 | 57 | 5819 | 5942 | 4 | 6364 | 1 | 1 | 0 | 0 | 0/0/0 | True | 0.300 | 1.000 | 0 |
| s-rg-stats-bytes | haiku | off | 0.039 | 35 | 130 | 17124 | 5432 | 6 | 9493 | 3 | 0 | 0 | 0 | 0/0/0 | True | 0.054 | 0.200 | 0 |
| s-rg-stats-bytes | haiku | on | 0.031 | 27 | 106 | 14181 | 6414 | 7 | 7845 | 2 | 0 | 0 | 0 | 0/0/0 | True | 0.364 | 0.500 | 0 |
| s-rg-stats-bytes | sonnet | off | 0.236 | 20 | 71 | 6081 | 2293 | 3 | 7088 | 2 | 1 | 0 | 0 | 0/0/0 | True | 0.375 | 0.500 | 0 |
| s-rg-stats-bytes | sonnet | on | 0.126 | 9 | 28 | 3217 | 4072 | 5 | 4072 | 3 | 0 | 0 | 0 | 0/0/0 | True | 0.417 | 0.500 | 0 |
