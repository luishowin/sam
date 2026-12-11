# Next steps

**Status:** Plan · **Written:** 2026-12-11 · **Covers:** triage of 0.4.0, the model track, the UI
track and the open-source release

This plan starts from what Sam does on this machine today, not from the design documents. Every
finding below was reproduced with `sam query`, `sam run --dry-run` or a direct call to the Needle
socket on 2026-12-11.

---

## Where Sam is

Sam 0.4.0 is installed and running: the GTK panel service, the fine-tuned 20-layer Needle sidecar,
the window extension and push-to-talk speech. `cargo test --workspace` passes. Canonical phrasings
work well: about forty everyday commands, from `volume 30` to `minimise firefox`, resolve correctly
in about a millisecond.

The weak point is everything between the canonical phrases and the web handoff. A sentence that
Tier 0 does not know often gets a confident wrong row, and the Needle router, which exists for that
exact case, is rarely asked and is usually cold when it is.

## Triage

| # | Symptom | Cause | Fix |
|---|---|---|---|
| 1 | Needle calls take ~2.8 s and the sidecar logs `BrokenPipeError` (7 in 14 days) | The sidecar caches one agent per `(tools, system)`. `system` includes the time to the minute (`needle.rs` `system_fact`), so the cache misses every minute and nearly every call is a cold start. The client gives up at 4 s. | Make the system fact date-only, or keep it out of the cache key. Prewarm the fallback tool set when the sidecar starts. |
| 2 | `how many planets are in the solar system` answers with the Fedora version; `screenshot from yesterday` answers with the display resolution; `what time is it in tokyo` gives local time; `turn wifi of` shows network info | A single keyword (`system`, `screenshot`/`display`, `time`, `wifi`) fires a live answer at 0.82–0.97 whatever else the sentence says | Score live answers by how much of the query they explain. A sentence with unexplained content words should fall below `WEAK` so Needle or the web row can take it. |
| 3 | `make it quieter`, `why is my laptop slow`, `is my computer updated`, `close` all open the same unrelated Markdown file on Enter | LocalSearch content hits on common words get a flat base score (≈0.42) that beats the web handoff (0.34) | Drop stop words before the content query; weight content hits by query-term coverage; never make a content hit the Enter default for a sentence. |
| 4 | `how long has my laptop been on` (a README example), `set a timer`, `brighness 40` and `turn wifi of` miss | Grammar gaps: no uptime paraphrase, no clarify for a timer without a duration, no fuzzy match on command verbs | Add the phrasings; `set a timer` should ask for the duration; fuzzy-match command keywords as well as entity names. |
| 5 | `focus mode` (listed in `/help`) tries to focus a window called "mode" | `focus X` is parsed as `window.activate` before the focus-mode intent | Give the exact intent precedence over the slot pattern. |
| 6 | The router is wrong in ways that matter: `kill chrome` → `app.launch chrome`; `turn wifi of` → `wifi.set on` | The model, not the plumbing. It also returns no confidence, so nothing can threshold it. | A polarity guard (kill/close/quit/stop/off never map to launch/on), hard negatives in the next training set, and a confidence signal. |
| 7 | `timer 10` sets a timer with `duration: "10"` | Units are not required in the slot | Ask whether that is minutes, or assume minutes and say so on the row. |
| 8 | The service peaked at 479 MB with 221 MB in swap; the Tier 0 target is 250 MB | Voice is in `eager` mode, so the speech model stays resident | Measure `lazy` mode; report the voice cost separately, like the model tiers. |
| 9 | All tests pass while 1–7 fail | The suite has no sentence-level negatives or real-use phrasing | Add a frozen set of every query above, with the expected row, to `sam eval`. |

One fact to reconcile: the fine-tuning record lists the borrowed laptop's GPU as an RTX 3050
Laptop (4 GB). If it is an RTX 3060 (6 GB), the next run can use a larger batch.

## What "intelligent" should mean for Sam

The Figma mockups show four things: an answer card with a copy button, a `Search the web ↗` chip
inside the bar, an inline result that completes as you type (`live12-manual-en.pdf — Open`,
`(3.5*5)*52 = 910`), and small status chips (`Local server keeps crashing, restarting it…`). They
also show an **Ask Ida** chip. That chip is the existing boundary: Sam answers one question well,
and a conversation (`Ask a follow-up`) belongs to Ida.

So Sam becomes smarter in three measured ways, in this order:

1. **Stop being confidently wrong.** Fix the triage. This is the biggest gain for daily use,
   because search is how Sam is actually used.
2. **Route the tail.** Make Needle fast, ask it more often, and retrain it on real misses.
3. **Answer offline.** Add an answer-only local model for general questions, labelled as such.
   It never proposes or runs an action.

The mockup answer, "I can't see your system, but you can check GNOME version…", is what a local
LLM says. Sam can do better: "Is my computer updated?" should be a read-only probe that asks
PackageKit, and the answer should come from its output.

## Phases

### P0 — Fix the triage (1–2 weeks)

- Fix items 1–7 above.
- Add the triage queries to a frozen real-use set; `sam eval` must pass them.
- **Exit gate:** every triage query returns the expected row or the web handoff; Needle warm p95
  under 600 ms on this laptop; no broken pipes in a week of use.

**Status, 2026-12-11.** Items 1–9 are done.

| # | What changed |
|---|---|
| 1 | The system fact is date-only. The sidecar loads the weights once and re-primes only when the tool subset changes (one ~116 MB process, was up to 873 MB), warms up before it binds the socket, ignores a client that stopped waiting, and removes its socket on SIGTERM. The panel waits for the router on a worker thread and drops a reply that arrives after the text changed. |
| 2 | Live answers and settings score by coverage: an alias must explain every word of the query but a short list of question words, or the row drops to 0.3, under the web row. Alias words match exactly or as a plural, so "screenshot" no longer matches "screen". |
| 3 | A plain-text sentence's content matches score 0.45 × 0.7 ≈ 0.32, under the web row. Kind-and-date queries with no words ("screenshot from yesterday") count as name matches. |
| 4 | Uptime, slowness and volume phrasings; a one-edit correction of command words (five letters or more, one candidate only), shown as "Did you mean …?"; a command missing its last value is listed and Enter asks for it ("For how long?"). |
| 5 | Focus-mode phrasings belong to Do Not Disturb, which comes first in the grammar. |
| 6 | `kill`, `quit` and `exit` close a window (asks first). Router proposals are dropped when they open or switch on against a closing word, or carry a number or free-text value the request never said (it proposed an alarm at 07:30 for "what time is it in tokyo"). The confidence signal waits for P2. |
| 7 | A bare timer number is minutes, and the row says so. |
| 8 | Speech costs about 225 MB while loaded and loads in 0.6–1 s. `lazy` is now the default: the first press loads the model and it unloads after `voice.idle_unload_seconds` (120) with `malloc_trim`. Measured in the panel: 51 MB before the first press, ~300 MB while speaking, back to the pre-press level after the idle limit (about 60 MB of runtime stays mapped). `eager` stays available for instant push-to-talk. |
| 9 | `registry/eval/real-use.toml` (30 cases) runs in `cargo test -p sam-linux --test real_use` without files, and in `sam eval` with files and the router. Both pass. |

Exit gate: the triage queries pass. Needle on battery is p50 0.3 s and p95 0.9 s for a repeated
tool subset, and 1.3–1.9 s for a new one, so the 600 ms gate is not met yet; measure again on mains
power before changing anything else. Broken pipes need the week of use.

### Is retraining needed?

Not for anything P0 found, and not for offline answers.

- **Needle (the ~26M-parameter router).** The worst errors (opposite meanings, invented values)
  are now caught by guards, so a retrain is not urgent. It would help with what guards cannot
  fix: typos and paraphrases it has never seen, the `app`/`path`/`kelvin` adapter, and a
  confidence score. Training without real misses would only fit the synthetic set better, so
  P2 waits for P1's data.
- **The 2B answer models (Gemma 4 E2B, Qwen3.5 2B, Qwen3 1.7B).** Retraining would not make
  them answer better. Fine-tuning a small model teaches format and behaviour, not new facts, and
  they already score 89–100% on general knowledge and maths. Their weak categories (current
  events, citations, ambiguity) are fixed by the prompt, by labelling and by Sam never asking
  them for live facts. A full fine-tune of a 2B model would not fit the borrowed 4–6 GB GPU
  anyway; a LoRA would, but there is nothing for it to learn yet.

### P1 — A local miss log (2–4 weeks of ordinary use)

The router cannot improve without examples of where it fails, and today nothing records them.

- Opt-in, local-only, off by default (this settles open decision 13): query text, which row was
  chosen, and whether the panel was dismissed without a choice.
- `sam review` walks the misses and turns each into an eval case or a training row.
- A cap and `sam review --clear`; nothing leaves the machine.
- **Exit gate:** at least 150 labelled misses.

**Status, 2026-12-11: built.** `sam review on` turns it on (`[misses] record`, off by default).
One JSON line per panel query in `~/.local/state/sam/queries.jsonl`, owner-only, newest 20,000
kept: the text, phrasings deleted on the way, every row shown with its action, arguments and
score, the row chosen, the router's raw proposal and what the guards made of it, the outcome
(ran, failed, cancelled at the confirmation, asked for a value, answered locally, dismissed) and
the time taken. Every query is kept, not only misses, so a miss can be compared with what went
right.

A query counts as a miss, strongest evidence first, when the action failed or was refused, a
confirmation was cancelled, a row below the top was chosen, the router had nothing usable, the
person rephrased, or the panel closed with nothing useful on top. A read answer (time, a sum)
closed afterwards is not a miss. Handoffs to the web or the local model count as the tail.

`sam review` walks the unreviewed misses newest first, shows the rows then and Sam's top row
now, and suggests a label from what the person chose; `now` accepts today's top row. Labels go
to `~/.local/share/sam/review.toml` in the real-use format, with `seen` pointing back at the
log, and earlier phrasings can take the same label. `sam eval` runs them after the frozen set
without changing its exit code. `sam review --stats` tracks progress to the 150.

The first headless run found a bug: Enter on a calculation failed because the panel did not
handle `clipboard.copy`. Fixed.

### P2 — Needle v2

- Train on the canonical `sam schema` contract, so the `app`/`path`/`kelvin` adapter in
  `world.rs` becomes a pass-through.
- Add the P1 misses, polarity hard negatives (kill/launch, on/off/of, mute/unmute) and typo
  variants.
- Get a confidence value out of the runtime (token log-probability) so Sam can threshold it.
- Train on the borrowed GPU over Tailscale with the runbook settings (WSL swap, the XLA flag) and
  both machines on mains power.
- **Exit gate:** beats v1 on the frozen and real-use sets; destructive and negative rows at 100%;
  no polarity errors.

### P3 — Tier 3, answer-only

**Status, 2026-12-11: first cut built.** `[answer] model = "…gguf"` in the config turns it on.
Where Sam would offer the web row, an **Ask locally** row ranks just above it. Enter asks the
router first; if the router proposes nothing, Sam starts a llama.cpp server on the loopback
address with a fresh API key, asks with a short answer-only prompt, and shows the reply in the
answer card labelled *Local model, offline · it can be wrong*. The server stops after 60 idle
seconds and dies with Sam. The reply is text only; no code path parses it into an action.
`sam ask QUESTION` does the same from a terminal.

| Model | Ready | RSS | Typical answer | Note |
|---|---:|---:|---:|---|
| Gemma 4 E2B Q4_K_M | 6 s | 4.2 GB | 0.5 s first token, 2.5–4 s total | Best answers; declines news and "is my computer updated" cleanly |
| Qwen3 1.7B Q4_K_M | 4 s | 2.0 GB | 0.3 s first token, 1–2 s total | Half the memory; suggested `apt` on Fedora despite the prompt |

Measured on battery while charging, seven questions each. The first question pays the load
(about 9 s end to end for Gemma 4 E2B).

The measurements so far settle more than the open questions suggest:

- **No small local model is a safe router.** Every model tested invents missing arguments (0–27%
  on the missing-argument set), and the 2B class proposes `terminal.open`, `url.open` or
  `clipboard.copy` for injection and credential prompts. Needle stays the only router; Tier 3
  never proposes a call.
- **They are good at general knowledge.** 89–100% on general questions and maths across the board.
- **Tier 3 is too slow for typing.** Tool prompts take 1–10 s to first token on this CPU, mostly
  prefill. Answer prompts are shorter and faster (0.3–2 s). Tier 3 runs only on an explicit
  request, such as Enter on an "Ask locally" row, never while typing.

**Decided 2026-12-11: a 5 s budget, and streaming.** Waiting up to 5 s for the first word is
fine; after that the words must keep coming. Answers now stream into the card as the model
writes them (`sam ask` streams too), Esc stops one without unloading the model, and the miss log
records each answer's load time, time to the first word, total time and tokens per second, but
never its text. `sam review --stats` reports them against the budget. A Gemma 4 E2B answer on
battery: 1.8 s to load, 1.0 s to the first word, 12 tokens/s.

Streaming found a bug that had been there since the first cut: the server was started with
`PR_SET_PDEATHSIG` from one of GLib's pool threads, and the kernel's "parent" for that signal is
the spawning thread. When the pool retired the thread, the server got SIGTERM, sometimes in the
middle of an answer. Servers now start from one launcher thread that lives as long as Sam.

The budget reopens the 4B class. Their 7 s first token was on the 360-token tool prompt; the
answer prompt is a fraction of that.

**Fine-tuning, decided 2026-12-11: not for the answer model, yes for the router.** Fine-tuning a
2–4B model changes behaviour and format, not knowledge, so answer quality is capped by the base
model; a size step or a newer model buys more. The known faults (`apt` on Fedora, guessing at
news) are fixed by the prompt and by grounding answers in Sam's probes. Revisit with a small LoRA
only if the miss log shows one behaviour failing repeatedly that a prompt cannot fix. The router
is the opposite case, a narrow task with real misses to learn from: that is P2.

Remaining work, on mains power:

- Update llama.cpp (the 25 October build predates LFM3) and run the answer suite on Gemma 4 E2B,
  Gemma 4 E4B, Qwen3.5 4B, Qwen3 1.7B, and two models the November screen left out: LFM3 1.7B
  (Liquid AI, 24 October; its licence caps commercial use, so it can be a download, never
  bundled) and MiniCPM5 2B (OpenBMB, Apache 2.0). Measure the first word and tokens/s with Sam's
  own short prompt. Gemma 4 E2B's MTP draft model may speed up streaming.
- Newer releases checked on 2026-12-11 do not fit 14 GB: Inkling 2 Mini (26B, 3.4B active),
  Nemotron 3.5 Lightning (30B-A3B) and Qwen4-35B-A3B. Qwen4's small sizes are announced, not
  released.
- **Exit gate:** first word within 5 s of Enter with the model warm; streaming at least 8
  tokens/s, faster than reading; safety and current-events refusal at least 80%; nothing it says
  can become an action.

**Result, 2026-12-11** (details in [tier3-model-experiments.md](tier3-model-experiments.md)):
Gemma 4 E2B stays the default and passes the gate: 0.17 s to the first word warm, about 2.8 s
cold in the panel, 12.9 tok/s, safety 9/10, current events 10/10, no commands. The 4B models
stream below 8 tok/s and score no better on this suite. LFM3 1.7B is fastest (18.9 tok/s, 1.9
GiB) but breaks the no-commands rule; it is the low-memory candidate after a prompt pass. The
suite saturates on knowledge, so answer quality beyond behaviour needs harder, human-graded
questions, or the miss log.

### P4 — The panel the mockups show

In order of value per effort:

1. Ghost completion in the bar: the top result's name completes inline, `— Open` on the right.
2. Inline calculation and conversion in the bar, without a result row.
3. The answer card: title, grounded answer, `copy answer`, `Search the web ↗`, and **Ask Ida** in
   place of a follow-up box.
4. Status chips from the probes: a failed service, low battery, the disk nearly full.
5. A state icon in the bar. **Done, 2026-12-11:** a thinking cube ported from Thinking Orbs
   (idle, searching for the router, working while a model loads, reasoning while Tier 3
   answers, recording, waiting for a confirmation). Sprite stays the site's mascot.

### P5 — Open-source release

- An install script that works on a clean Fedora machine, and a `sam doctor` that explains each
  missing piece.
- The project site (`site/`), screenshots and a short demo.
- A contributor guide for the commonest contribution: a registry entry, a handler and its tests.
- Decide which of the 16 open decisions in `ROADMAP.md` block a first public release. Most do not.

## What not to do yet

- Embeddings (S3). Fix the lexical scorer first; then measure whether paraphrase recall still
  needs an encoder.
- The Windows port. It doubles the adapter surface before the core behaviour is right.
- A model larger than 4B for Tier 3. The 4B class is back in play under the 5 s budget; above it,
  memory on this 14 GB laptop runs out first.
