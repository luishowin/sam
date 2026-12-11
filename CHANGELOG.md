# Changelog

## Unreleased

- **Miss log (P1)**: an opt-in, local record of panel queries, off by default. `sam review on`
  starts it: each query, any earlier phrasing deleted on the way, the rows offered, the row
  chosen, the router's proposal and whether the action ran, failed or was cancelled go to
  `~/.local/state/sam/queries.jsonl` (owner-only, newest 20,000 kept). `sam review` walks the
  misses newest first, suggests a label from what was chosen and saves it to
  `~/.local/share/sam/review.toml` in the real-use format; `sam eval` runs those labels after
  the frozen set. `sam review --stats`, `--list [--all]` and `--clear`.
- **Fix**: Enter on a calculation or conversion copies the result. The panel never handled
  `clipboard.copy`, so it reported "carried out by the panel" instead. The miss log found it.
- The idle cube turns 15% slower.
- The "Ask locally" row has its own icon, a frame with two sparkles, in place of a question
  mark. Sam's own icons are compiled into the binary (`glib-compile-resources`, part of
  glib2-devel, is now needed to build).
- **Fix**: `scripts/install-user.sh` no longer installs its own hicolor `index.theme` into
  `~/.local/share/icons`. It listed only app folders and hid the system's index, so GTK skipped
  other icons there. The installer removes the old file if it is unchanged, and `--uninstall`
  now also removes Sam's scalable icon.
- **Answers stream**: a local answer appears word by word as the model writes it, in the card
  and in `sam ask`, which also prints the load time, the first word and tokens per second. Esc
  stops an answer and the model stays loaded. A reply that ends before the server says it is
  done is reported as cut off, not shown as complete.
- **Fix**: the local model server was killed at random, sometimes mid-answer.
  `PR_SET_PDEATHSIG` follows the thread that spawned the server, and the panel spawned it from a
  GLib pool thread that could exit. Servers now start from one long-lived launcher thread.
- The miss log records each local answer's timings (never its text); `sam review --stats`
  reports them against a 5 s budget for the first word.
- **Tier 3 benchmark, December run**: the harness can ask with Sam's own prompt and the prompt
  cache on (`--answer-system sam --cache-prompt`), records the streaming rate and counts answers
  that suggest commands. Six models on llama.cpp b13190: Gemma 4 E2B stays the default; LFM3 1.7B
  and MiniCPM5 2B were added to the matrix.
- **Questions go to the answer model**: Enter on "Ask locally" for a what/who/when/where/why/
  which/how question skips the action router, which had proposed `help.show` (copy the help
  text) for "How many seconds are there in twenty-four hours?". The router may propose
  `help.show` only when the request mentions help or commands. The query is in the real-use set.
- **Answer card formatting**: the local model's LaTeX (`$A = \pi r^2$`) shows as maths
  (A = π r², √, fractions, sub- and superscripts) and its Markdown as bold, italic and code;
  Copy gives the same text without the markup. Dollar amounts stay as they are. The prompt asks
  for a formula when one helps.
- **Thinking cube**: a small purple cube of crosses sits before the caret and shows what Sam is
  doing: a slow turn when idle, a hopping lens while the router decides, a ring of light while a
  model loads, a wandering lit path while the local model answers, a pulse while listening and a
  circling comet while a confirmation waits. Ported from Thinking Orbs (MIT). It draws only while
  the panel is shown, at 20 fps when idle, and holds still when animations are off.
- The bar's prompt is "Search files, apps, settings or ask a question".

- **Ask locally (Tier 3, first cut)**: with `answer.model` set to a GGUF chat model, an "Ask
  locally" row sits just above the web row. If the router has no action for the text, a
  llama.cpp server starts on demand, answers in the card (labelled as a local model that can be
  wrong) and stops after 60 idle seconds. It listens on loopback with a random API key and dies
  with Sam. Its reply is never parsed into an action. `sam ask QUESTION` answers from a
  terminal; `sam status` shows the answer model.
- **Voice is lazy by default**: the speech model (about 225 MB) loads on the first press and
  unloads after `voice.idle_unload_seconds` (120) without use. `eager` keeps it loaded.

- **Needle sidecar**: loads the weights once and re-primes the runtime only when the tool subset
  changes, instead of a worker process per subset; one process of about 116 MB (was up to
  873 MB). It warms up before binding its socket, ignores clients that stopped waiting (the
  `BrokenPipeError` log lines) and removes the socket on SIGTERM. Sam's system fact is date-only,
  so the prompt no longer changes every minute.
- **Router guards**: a proposal that opens or switches on against a closing word ("kill chrome"
  → launch) or carries a value the request never said (an alarm at 07:30 for "what time is it in
  tokyo") is dropped. The panel waits for the router off its main thread.
- **Ranking**: live answers and settings must explain the whole query, or they rank under the web
  row ("how many planets are in the solar system" no longer answers with the OS version). Content
  matches for a typed sentence rank under the web row too.
- **Grammar**: focus mode is Do Not Disturb; `kill`/`quit`/`exit` close a window; "make it
  quieter", "why is my laptop slow" and more uptime phrasings; one-letter slips in command words
  are corrected and shown ("Did you mean …?"); a command without its value asks for it on Enter
  ("set a timer" → "For how long?"). A bare timer number is minutes, and the row says so.
- **`sam eval`** and `registry/eval/real-use.toml`: the 0.4.0 triage queries as a frozen set, also
  run by `cargo test -p sam-linux --test real_use`.
- **Uptime** says "1 day", not "1 days".
- **App icon**: the white tile has GNOME's margin and rounded corners instead of filling the
  whole square; the PNG, the design copy and the site favicon follow.
- **Clean-up**: removed dead code (unused launch helpers, frame stats, row states, CSS), the empty
  `examples/` placeholder and an unreferenced mockup; `tests/README.md` is now `docs/testing.md`.
  The workspace builds without warnings.

- **App icon**: a new pixel-letter SAM logo (`#6E7AFF` S, `#546685` AM, white tile) replaces the
  SAM SEE photo icon. It is used in the scalable and 512 px icons, `docs/design/app-icon.svg` and
  the project site.
- **Project site**: `site/`, a one-page guide to what Sam does, how it works and where it is
  going, published to GitHub Pages by `.github/workflows/pages.yml`.

## 0.4.0 — 2026-11-24

- **Offline UK-English dictionary**: a bundled Wiktionary extract behind `dictionary.lookup`,
  with UK definitions, examples, synonyms, antonyms, Received Pronunciation, hyphenation and
  etymology. Up to six senses per part of speech are kept. The data is three sorted TSVs with
  fixed-size offset indexes, memory-mapped on first use; inflected forms fall back to their
  headword. The data is CC BY-SA 3.0 and the WordNet lemma list is used only to bound the
  headwords.
- **Automatic definition preview**: after a 250 ms pause on one word, the panel adds a
  definition row with the first sense. It sits at the bottom when files or a command matched;
  when only the generic file-search row exists, it leads. Clicking it opens the full dictionary
  card; the dictionary is never loaded at startup or on ordinary searches.
- **Screen colour picker**: `color.pick` takes one screenshot through
  `org.freedesktop.portal.Screenshot`, shows it in a preview window, and reports the hex, RGB
  and HSL values of the pixel the person clicks. The temporary capture is deleted immediately
  afterwards. A model proposal asks for confirmation; a person picking the row may run it.
- **Grammar**: a `{word:word}` slot captures exactly one word so patterns can have text after
  the slot, used by "what does … mean".
- **Packaging**: the RPM installs the dictionary under `%{_datadir}/sam/dictionary/`, ships the
  Wiktionary and WordNet licences and requires `xdg-desktop-portal`.

## 0.2.0 — 2026-11-07 (candidate)

Local candidate. Not the declared LTS: the real-use set, per-risk safety suite, sidecar p95 and
canonical retrain are still open.

- **Needle Tier 1**: optional sidecar on a Unix socket, candidate retrieval, `[]`/clarify
  contract, model-to-runtime adapter and a reviewed low-risk automatic allowlist.
- **Schema exporter**: `sam schema` and `sam schema --fingerprint` generate the canonical
  catalogue from the registry.
- **Window control**: GNOME Shell 51 extension, D-Bus client, target resolver, geometry,
  fake backend and `sam setup` install/undo. The extension loads at the next login.
- **Probes**: fixed read-only uptime, boot history, battery, failed services, disk, network and
  temperature probes with timeouts and output caps.
- **Everyday actions**: `clock.open` and `notes.open`.
- **Packaging and install**: `scripts/install-needle-dev.sh`, a pinned 68 MB Cactus runtime,
  model and user service; the frozen 0.1.0 RPM remains the rollback.
- **Policy**: `Origin::Model` is distinct from `UserSelected`; `window.close`, lock, session
  changes, destructive and privileged actions confirm.
- **Docs**: `docs/stable-baseline.md`, `docs/needle-lts.md`, updated window, investigation,
  model-tier, evaluation, security and performance notes.

## 0.1.0 — 2026-11-05 (frozen baseline)

The installed Fedora 45 RPM that is known good on this machine.

- Deterministic registry, grammar, ranking, policy and typed results.
- Fedora/GNOME apps, files, folders, settings, live state, hardware, networking and display.
- Local push-to-talk speech, timers and alarms, terminal configuration and a Unix-socket API.
- No model tier, no window extension, no probes.

Checksums and rollback are in [`docs/stable-baseline.md`](docs/stable-baseline.md).
