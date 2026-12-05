# Memory governor

Lazy loading decides **when** things load (see [LAZY_LOADING](LAZY_LOADING.md)).
The memory governor decides **when they may be dropped again**: a reactive
layer that sheds re-fetchable caches under RAM pressure — and does nothing at
all while memory is comfortable.

## The budget

Every 4 seconds the UI samples the process RSS (`VmRSS` from
`/proc/self/status`) and publishes `MemoryTick { rss_kb, budget_kb }`.

The budget is **growth above a baseline**, not an absolute RSS: the baseline
is the RSS at the first tick, and the allowance on top of it defaults to
50 MB (`TUX_MEM_BUDGET_MB` to change). So `rss < baseline + 50 MB` means
"comfortable" regardless of how large the binary and libraries already are.

Watch it with:

```bash
TUX_MEM_STATS=1 ./tux-store
# [mem] rss=131072 budget=184320 ratio=0.71
```

## Rules

- **Under budget, nothing changes.** Loading, scrolling and navigation behave
  byte-for-byte as before the governor existed.
- **Never evict what is on screen.** The grids report their visible row
  ranges via the `*-icons_needed` callbacks; those icons are protected, as
  is the icon of the open package page.
- **Only re-fetchable data is shed.** Everything dropped can be rebuilt from
  data the modules still hold (disk icon cache, `Paged.all`, a fresh
  backend call) — nothing is lost, it is just loaded again on demand.

## What is shed, and when

| Cache | Trigger | What happens |
|---|---|---|
| Icon LRU (ui) | `ratio ≥ 1.0` evict 25% · `ratio ≥ 1.5` evict 50% | Oldest non-visible icons are dropped and re-requested (cheap disk-cache decode). Hard cap 300 regardless of pressure. |
| Paged models (ui) | tab changed · package page opened · Back · pressure | The model left behind shrinks to its first page (35 search / 60 installed / 60 browse, hard cap 300). `Paged.all` is kept. |
| Details cache (search) | `MemoryTick` over budget | All entries except the open package's are dropped. Cap lowered 32 → 12. |
| Taxonomy sections (ui) | a different side-menu section is opened | Cached sections are cleared; only the section on screen is held. |
| Navigation history (ui) | always | Capped at 20 entries (Forward keeps its 50). |

The section caches are also still cleared on `OperationFinished`,
`ScriptEnded` and `EngineChanged`, exactly as before. The Home cache in
tux-search is untouched.

## Why this settles

Without the governor, every screen the user visits leaves its rows and
decoded icons resident forever, so RSS climbs with every search and every
repository browsed. With it, the resident set is bounded by what is on
screen plus one first page per list left behind — a realistic session
(dozens of packages, several searches, a large repository, screenshots)
settles with the steady-state growth rather than climbing without bound.

## Environment

| Variable | Meaning |
|---|---|
| `TUX_MEM_BUDGET_MB` | allowed growth above baseline, in MB (default 50) |
| `TUX_MEM_STATS` | set to `1` to log one `[mem]` line per tick |
