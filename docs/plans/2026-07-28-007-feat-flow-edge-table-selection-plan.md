---
title: Flow-Edge Table Selection - Plan
type: feat
date: 2026-07-28
topic: flow-edge-table-selection
artifact_contract: ce-unified-plan/v1
artifact_readiness: implementation-ready
product_contract_source: ce-plan-bootstrap
execution: code
---

# Flow-Edge Table Selection - Plan

## Goal Capsule

- **Objective:** Give the single hands-on operator a table-selection instrument that measures per-pool flow composition, plus an entry posture that removes swap friction, so a sub-$1k operator can find out whether a real net edge exists in micro-TVL Base pools.
- **Product authority:** The Product Contract below owns product behavior. This plan owns the operator's own trading instrument. Packaging the same instrument as a product other LPs pay for is a related area and is not active scope.
- **Product Contract preservation:** R1–R19 unchanged in meaning and numbering. The Outstanding Questions section was removed because planning answered every item in it: pagination and cursoring by KTD1 and KTD2, net-edge units by KTD5, the sellability notional by KTD9 and U8, reference range and window offset by KTD12, address-diversity normalization by KTD13, and the markout horizons and ambush expiry by the constants named in U2 and U9.
- **Execution profile:** Read-only Select work lands first and carries no capital risk. Capital-touching work (U6–U10) must not run against a funded wallet until the Verification Contract's validation gate passes.
- **Stop conditions:** Stop and surface rather than guessing if the subgraph swap schema differs from what Dependencies records, if Graph query cost for a 24-hour enrichment run proves prohibitive, or if the reference-position walk cannot be made to agree with a hand-computed fixture.
- **Tail ownership:** No PR or landing strategy is prescribed. Follow repo conventions; the operator decides how work lands.

---

## Product Contract

### Summary

Rank pools by flow composition instead of yield. The screener gains per-pool markout, flow imbalance, address diversity, and hour-of-day structure, and ranks by fees net of estimated markout loss. Entries become one-sided out-of-range placements funded from a single token, which removes the entry swap. A retrospective check on indexed history must show the new ranking beats gross APR before any capital trusts it.

### Problem Frame

The operator has roughly fifteen recorded positions at $8–$40 each, kept by hand in `notes.md`. The Learn ledger has recorded nothing — `data/trades.jsonl` does not exist. Outcomes are mixed with one severe loss (`Grippy/Weth: $29.98 -> $13.31`). At that sample size, bad selection, bad timing, and ordinary variance are indistinguishable.

Two structural problems sit under those results.

First, selection points at the wrong target. `configs/screening/default.toml` gates on `min_gross_fee_apr_percent = 50.0` and ranks by gross APR. Fee intensity and adverse selection both rise with volatility, so a high-APR pool is partly a pool that is being arbitraged hard. The screener's `VOLUME_USD` column merges two opposite flows: noise flow that round-trips and pays the LP, and informed flow that only arrives when the LP's quote is stale and extracts from it. Nothing in Select distinguishes them.

Second, entry friction sets a floor under the holding period. A two-sided mint requires swapping into the token mix and swapping out on close, crossing the pool's fee tier plus slippage in both directions. On the 1% tier the operator has favored, that toll is roughly 2–3% of notional and takes over a day of fee accrual to clear — and a day and a half in a micro-cap Base pool is long enough for the Grippy outcome. The floor is lower on cheaper tiers, which is where the live micro-TVL flow actually sits (see Dependencies / Assumptions), but it does not disappear. A one-sided entry removes the swap legs rather than shrinking them.

Concentrating tightly in a $30k-TVL pool is a real edge in one respect: no operator running meaningful size can take that seat. But owning a large share of the active range amplifies fee income and adverse selection in the same proportion. Concentration alone is symmetric. Flow composition is the only thing that breaks the symmetry, and it is currently unmeasured.

### Key Decisions

- **Rank by net edge, demote gross APR to a diagnostic.** Fee intensity without a toxicity adjustment selects for the pools most likely to trade against the operator. Governs R6, R7.
- **One-sided out-of-range entry as the default posture.** Deleting the entry swap attacks the binding constraint at sub-$1k size instead of optimizing around it. Governs R13, R14, R15, R16.
- **Validate the metric on history before committing capital to it.** The whole thesis rests on markout predicting realized LP outcomes, and that is checkable for free. Governs R9, R12.
- **Score the check by walking a reference position through the swap stream, on a later window than the ranking used.** Out-of-range dead time is the failure mode the trade diary records, and a closed-form loss term computed from start and end price cannot see it. Governs R9, R10.
- **Build a grinder's cockpit, not an unattended machine.** The operator is at the keyboard for hours a day, so reliability apparatus that exists to make autonomy safe is unearned cost now.
- **Markout anchors on the pool's own price, not an external reference.** Target pools are frequently the only venue their token trades on, so no external price exists to compare against, and pool-price reversion is what determines the realized outcome anyway. Governs R2.
- **Base only for v1.** Swap-level fetching across four screener chains multiplies Graph query cost, and every recorded episode is Base. Governs R1.
- **Sellability veto is in scope despite the added external dependency.** A one-sided fill leaves the operator holding the token and needing to sell it; an unsellable token turns a partial loss into a total one. Governs R17.
- **The deliverable is a measured net edge, not a dollar income target.** Sub-$1k capital cannot produce income at any credible return rate, so the verified measurement is the asset.

### Requirements

**Flow-composition metrics (Select)**

- R1. For each pool that survives the existing junk and edge filters **and is taken under the enrichment cap** (KTD4), the screener fetches swap-level history over the lookback window, capturing per-swap direction, size, resulting pool price, initiating address, and timestamp. Survivors past the cap keep composition metrics unavailable (R8) rather than receiving a silent zero.
- R2. The screener computes size-weighted markout per pool at 5, 30, and 60 minute horizons: the signed difference between the pool price immediately after each swap and the pool price at the horizon, oriented so positive means the liquidity provider gained.
- R3. The screener computes flow imbalance per pool: absolute net directional volume divided by total window volume.
- R4. The screener computes the count of distinct initiating addresses, swaps per distinct address, and the share of window volume attributable to the single most active address.
- R5. The screener buckets markout by hour of day in UTC per pool, so diurnal structure in flow composition is visible without a separate query.
- R6. Net edge — window fees net of estimated markout loss — is the intended ranking key. Gross fee APR remains a displayed column. **Landing is two-stage:** until a passing validation verdict is recorded, the shipped default sort stays gross APR and net edge is selectable (`--sort-by net-edge`); after that verdict, shipped default sort becomes net edge and APR remains selectable.
- R7. Shipped policy defaults add an active `min_net_edge_rate` post-enrichment gate. The gross-APR floor remains in shipped defaults until the same post-validation step that flips the default sort to net edge, then it is removed so the table is not left ungated during the pre-validation window.
- R8. A metric that cannot be computed from available data is reported as unavailable, never as zero and never as a neutral default.

**Metric validation (Learn)**

- R9. A retrospective check compares, against indexed history only with no capital committed and no live position opened, whether net edge computed on one window predicts realized liquidity-provider outcome in a later window better than gross fee APR does.
- R10. Realized outcome is measured by walking the swap stream against a fixed-width reference range placed at the scoring window's start: fees count only for the share of the window price sat inside that range, net of the reference position's inventory value change.
- R11. The check reports a comparative rank statistic for each ranking against realized outcome, together with the sample size it was computed over.
- R12. Capital is not committed against net-edge ranking until the check shows net edge outranking gross fee APR on the validation window.

**One-sided ambush entries (Operate)**

- R13. Ambush entry is the default posture: a position opens with its range entirely on one side of current spot, funded from a single token.
- R14. Opening a one-sided position validates that the requested range lies entirely on the intended side of current spot and refuses the mint otherwise.
- R15. An ambush that spot never enters expires after a configured duration and closes, returning the deposited token.
- R16. An ambush that spot crosses into hands off to the existing exit-management path rather than re-minting.
- R17. Before an ambush is placed, a sellability check confirms a viable round-trip quote for the token notional a fill would leave held; a failed or missing quote blocks entry.

**Episode recording (Learn)**

- R18. Each episode records the net-edge and flow-composition metrics that justified entry alongside the existing open and close outcome.
- R19. Each episode records the settlement-token balance delta and the gas spent across the episode, so realized net can be derived without reconstructing chain state.

### Key Flows

```mermaid
flowchart TB
  A[Screener: junk + edge filters] --> B[Swap-level fetch for survivors]
  B --> C[Markout / imbalance / address diversity / hourly buckets]
  C --> D[Rank by net edge]
  D --> E{Operator picks a pool}
  E --> F[Sellability check on fill notional]
  F -->|no viable quote| G[Entry blocked]
  F -->|quote ok| H[One-sided mint, range fully off spot]
  H --> I{Spot enters range?}
  I -->|no, expiry| J[Close, deposit returned, gas only]
  I -->|yes| K[Hand off to exit management]
  J --> L[Episode recorded with entry metrics]
  K --> L
```

- F1. Table selection
  - **Trigger:** Operator runs the screener.
  - **Steps:** Existing junk and non-composition edge filters reduce the candidate set; swap-level history is fetched for survivors under the enrichment cap (Base only); composition metrics are computed; optional post-enrichment `min_net_edge_rate` filters attached metrics (R7); survivors are ranked (APR default pre-validation, net edge when selected or after the flip) and displayed with the diurnal breakdown.
  - **Outcome:** A ranked table where the top rows are the pools whose flow has been paying liquidity providers, not the pools with the most violent price action.
  - **Covered by:** R1, R2, R3, R4, R5, R6, R7, R8
- F2. Ambush placement
  - **Trigger:** Operator selects a pool from the ranked table and chooses a side and range.
  - **Steps:** Sellability is quoted for the notional a fill would leave held; the range is validated as entirely off spot on the intended side; a single-token mint is submitted; the justifying metrics are recorded with the entry.
  - **Outcome:** A resting order that earns fees if it fills, and costs gas alone if it does not.
  - **Covered by:** R13, R14, R17, R18
- F3. Ambush resolution
  - **Trigger:** Configured expiry elapses, or spot crosses into the range.
  - **Steps:** On expiry with no penetration, the position closes and the deposited token returns. On penetration, control passes to the existing exit-management path. Either way the episode's settlement delta and gas are recorded.
  - **Outcome:** Every episode terminates with a recorded outcome, whether or not it ever earned a fee.
  - **Covered by:** R15, R16, R19

### Acceptance Examples

- AE1. Range overlaps spot
  - **Covers R14.**
  - **Given:** Spot sits inside the operator's requested price range.
  - **When:** A single-token ambush mint is attempted.
  - **Then:** The mint is refused before submission, naming the overlap.
- AE2. Ambush never fills
  - **Covers R15.**
  - **Given:** An ambush placed below spot that spot never reaches.
  - **When:** The configured expiry elapses.
  - **Then:** The position closes, the deposited token returns, and the episode's only cost is gas.
- AE3. Token cannot be sold
  - **Covers R17.**
  - **Given:** A candidate pool whose volatile token returns no viable round-trip quote at the fill notional.
  - **When:** An ambush entry is attempted on that pool.
  - **Then:** Entry is blocked and the reason names the missing quote.
- AE4. Pool younger than the markout horizon
  - **Covers R8.**
  - **Given:** A pool with less indexed history than the 60-minute markout horizon requires.
  - **When:** Composition metrics are computed.
  - **Then:** The 60-minute markout is reported as unavailable, and the pool is not credited with a neutral or zero value in the net-edge ranking.
- AE5. Validation does not favor net edge
  - **Covers R12.**
  - **Given:** A retrospective run where net edge does not outrank gross fee APR against realized outcomes.
  - **When:** The operator considers committing capital on net-edge ranking.
  - **Then:** The gate holds and the ranking is revised before capital is committed.

### Success Criteria

- Net edge outranks gross fee APR against realized outcomes on the validation window, with the sample size stated.
- At least fifty episodes are recorded with entry metrics and settlement delta, giving Learn a base large enough to distinguish signal from variance.
- An unfilled ambush's total cost is gas, with no swap leg on entry or exit.
- The hour-of-day breakdown either shows a measurable difference in fees-per-unit-of-markout-loss across hours, or shows there is none — a null result here is a usable answer, not a failure.

<!-- ce-section: work-relationships -->
### How This Work Fits Together

This plan owns one area: the operator's own table-selection and entry instrument. The breakdown below is how the surrounding work is currently understood, not a committed roadmap.

- Instrument-as-product — packaging flow-composition ranking for other solo liquidity providers
  - Shares the metrics and ranking built here; no vendor currently sells honest pre-trade table selection
  - Can proceed independently of this plan's Operate changes
  - Still to decide whether it is worth pursuing at all, and on what surface
- Mid-flight fee harvesting (`ignore/SKIM_STRATEGY.md`)
  - Depends on position sizes large enough that a harvest threshold fires more than twice per episode
  - Enables monotonic realized profit once sizing supports it
- Unattended operation — persistent strategy state, transaction journaling, restart recovery, shadow mode, policy promotion (`ignore/fee-edge-ambush-strategy.md`)
  - Depends on a verified edge existing first; automating an unverified edge scales losses
  - Can proceed independently of this plan

### Scope Boundaries

**Deferred for later**

- Mid-flight fee harvesting. The design in `ignore/SKIM_STRATEGY.md` is sound, but a $3 harvest threshold against a $30 position fires perhaps twice per episode.
- A general Uniswap V3 replay simulator. R10 walks one fixed reference range through the price path to score pools; arbitrary range geometry, fee allocation by active-liquidity share, strategy simulation, and gas or slippage modelling are not in scope.
- Swap-level screening on Ethereum, Arbitrum, and BNB.
- Persistent strategy state, transaction journaling and recovery, shadow mode, and policy promotion.
- Regime classification and volatility-derived two-sided range geometry.

**Outside this product's identity**

- Custody of anyone else's capital, and vault-style automated liquidity management.
- Arbitrage or any strategy that competes on latency. The instrument identifies pools where liquidity providers are being picked off; taking the other side of them is a race against bots.
- Tax-grade profit-and-loss accounting.

#### Deferred to Follow-Up Work

- Tuning the markout horizon set and the reference-range width from evidence. The values named in U2 and U5 are starting points; retuning is a post-validation exercise, not part of this plan.
- Gating on address diversity. R4 reports it; using it as a filter waits until the validation run shows whether it carries independent signal (KTD13).
- Sharing transport code between the quote-only and swap paths beyond what KTD9 needs.

### Dependencies / Assumptions

- The Base Uniswap V3 subgraph exposes everything R1 needs. Verified against subgraph `43Hwfi3dJSoGpyas9VwNoDAv55yjgGrPpNSmbQZArzMG`: swap entities carry `origin`, `amountUSD`, `amount0`, `amount1`, `timestamp`, `sqrtPriceX96`, `tick`, `logIndex`, `transaction`, and `pool`. The `swaps` query accepts `where`, `orderBy`, `orderDirection`, `first`, `skip`, and `block`, so it can be pinned to an indexed block the same way the hourly fetch is. `src/api/the_graph/uniswap_v3/fetch.rs` currently queries only `poolHourDatas`.
- Markout can be computed in tick space. `tick` is present per swap and is log-price, so horizon differences need no decimals handling and are directly comparable across pools.
- Swap volume across Base Uniswap V3 runs around 8,000 per hour, so roughly 200,000 per day. Fetching swaps only for pools surviving the existing filters (as R1 specifies) is what keeps Graph cost bounded; a naive all-pool fetch would not.
- The live micro-TVL universe is large enough to select from. In one measured hour, 567 pools saw flow and 54 sat between $20,000 and $500,000 TVL with at least $200 of hourly volume.
- Live flow in that band skews to the 0.01% and 0.30% fee tiers rather than the 1% tier the operator has favored. Round-trip friction is therefore lower than the 1%-tier arithmetic implies, and the screener should not narrow to a single tier.
- One-sided minting works through the existing open path. Verified: `src/dex/uniswap_v3/position_manager.rs:117` rejects only when both desired amounts are zero (`:131`) and passes amounts through to the position manager mint.
- The slippage-derived minimum in the same open path assumes the mint consumes close to the full desired amount, which holds only for a range entirely off spot. Verified; this is why R14 is a hard gate rather than a warning.
- Noise flow from retail speculation on Base persists over the horizon that matters. Revenue depends on it. The diurnal and composition structure is a property of retail speculation generally rather than of Base specifically, so the instrument should port to whichever chain carries churn next.
- OKX quotes are available for thin Base tokens, and OKX access requires a VPN from the operator's location (recorded in `notes.md`).
- A pure quote-only aggregator route exists under the same signed client as `execute_swap` and accepts chain index, tokens, and amount without requiring a wallet address. **Verify once** against a thin Base token before U7 lands; stop and surface if quote-only is unavailable without building executable calldata.
- Pool-price markout partly conflates benign two-sided flow with plain low volatility, since both look like price returning to where a swap left it. Flow imbalance (R3) and address diversity (R4) are the intended counterweights, and the retrospective check (R9) is what confirms the combination predicts anything.
- Graph query cost rises with swap-level fetching. The magnitude is unmeasured and could constrain lookback or candidate-set size.

### Sources / Research

- `src/screening/` — existing aggregation, policy, and filter stages that R1 extends.
- `src/api/the_graph/uniswap_v3/fetch.rs` — hourly `poolHourDatas` fetching with pagination and cursor discipline; no swap-level query exists today.
- `src/dex/uniswap_v3/position_manager.rs` — `open_position` at `:117`, both-amounts-zero rejection at `:131`, slippage-derived minimums.
- `src/dex/uniswap_v3/strategies/static_inactive.rs` — existing out-of-range manager with a rebound exit after 25% range penetration; the closest existing shape to R16's handoff.
- `configs/screening/default.toml` — the gross-APR floor and edge gates that R7 changes.
- `ignore/SKIM_STRATEGY.md` — deferred harvest design, plus verified behavior of fee estimation and the collect-then-swap failure mode.
- `ignore/fee-edge-ambush-strategy.md` — the token-security veto list feeding R17, and the twelve-build dependency order that this plan deliberately does not follow.
- `notes.md` — the hand trade diary; the only existing record of outcomes. Also records that OKX access requires a VPN from the operator's location, and sketches the composite-score idea that R6 supersedes.
- `docs/ideation/2026-07-27-open-ideation.html` — prior ideation naming the APR trap and the absent screen-to-enter path.

---

## Planning Contract

### Key Technical Decisions

- KTD1. **Mirror the hourly-fetch pagination discipline for the swap query.** Block-pinned pages, page `_meta` validation, an `id_gt` cursor with a lexicographic advance check, a page cap that fails rather than truncating, and an injectable page source for offline tests — the failure modes are identical to `poolHourDatas` and that shape already refuses incomplete data. Governs R1.
- KTD2. **Enumerate swaps by entity-id cursor, then sort in memory by `(timestamp, logIndex)` before computing markout.** Swap entity ids are transaction-derived and not time-ordered, so the cursor guarantees complete enumeration but not sequence. Governs R1, R2.
- KTD3. **Derive the price path from the swap stream itself.** Each swap's post-swap tick is the pool price until the next swap, so no second price source is needed; a swap whose horizon extends past the window end yields an unavailable markout rather than a truncated one. Governs R2, R8.
- KTD4. **Cap swap enrichment at 50 pools; order survivors for enrichment inside the micro-TVL band `$20k–$500k` first, then by window volume within band, then out-of-band by volume.** Prefer pools in the live micro-TVL band the product targets before the global volume head, so the cost cap does not starve the intended universe. Pools past the cap keep unavailable composition metrics (defined-before-undefined ranks them last); report the un-enriched count on stderr. Ordering is never by APR (keeps the cost gate off the toxicity axis). Governs R1, R6, R8.
- KTD5. **Net edge is `(fees_usd + markout_pnl_usd(30m)) / tvl_usd`** — a dimensionless rate, with the tick-to-fraction conversion, the chosen horizon, and the denominator all fixed by the formula in High-Level Technical Design, which is its owning statement. An absolute dollar figure would rank by pool size, and an unconverted tick figure cannot be combined with a fee figure at all. Governs R6, R7.
- KTD6. **One composed `ambush` command wrapping pre-flight, mint, and monitoring.** (session-settled: user-directed — chosen over chaining `position open`, a standalone sellability check, and `strategy static-inactive`: one invocation per episode suits a hands-on operator placing many small entries.) Governs R13, R15, R17.
- KTD7. **Put the one-sided range guard in the shared open path rather than inside `ambush`.** A manual `position open` then gets the same protection, and the guard sits next to the tick snapping whose assumption it protects. Governs R14.
- KTD8. **Add a quote-only aggregator call that neither approves nor submits.** The existing `execute_swap` approves before quoting, which would spend gas to answer a read-only question. Governs R17.
- KTD9. **Define sellability as both round-trip legs returning a quote and retention above a floor constant.** A single missing quote or a punitive tax both mean the fill cannot be exited. Governs R17.
- KTD10. **Add expiry to the existing depth-gated monitor's idle state and reuse its decision functions.** Forking a second state machine would duplicate the penetration and rebound logic R16 already relies on. Governs R15, R16.
- KTD11. **Record entry evidence as a third ledger event keyed by trade id, not by widening the open record.** Threading Select metrics through the protocol adapter would put Select concepts in `position_manager`, against the stage boundaries in `AGENTS.md`. Governs R18.
- KTD12. **Walk parameters: a reference range of ±5% around spot at the scoring window's start, snapped to tick spacing, with a 24-hour ranking window scored against the next 24-hour window.** A symmetric fixed width keeps the comparison honest across pools; separate windows make the comparison out-of-sample by construction. Governs R10.
- KTD13. **Report address diversity as a diagnostic only in v1.** It is not a ranking input and not a filter until the validation run shows whether it carries signal independent of markout. Governs R4.
- KTD14. **Express the capital gate as a verification and done condition, not a code interlock.** An interlock refusing to place an ambush until a validation artifact existed was weighed and declined; the operator is the sole user and at the keyboard, so the gate lives in the Verification Contract. Governs R12.

### High-Level Technical Design

**Enrichment stage placement.** The new work is one stage inserted into the existing discovery pipeline, plus a changed sort key. Nothing upstream of `filter_snapshots` changes.

```mermaid
flowchart TB
  A[_meta query: pin block + deployment] --> B[RPC head + freshness check]
  B --> C[fetch_pool_hours: cursor-paginated hourly rows]
  C --> D[aggregate_pool_hours: window metrics]
  D --> E[filter_snapshots: junk + non-composition edge gates]
  E --> F[Order: micro-TVL band then window volume]
  F --> G[Take up to enrichment cap; Base only; report remainder on stderr]
  G --> H[fetch_pool_swaps per taken pool, pinned to same block]
  H --> I[Sort by timestamp, logIndex]
  I --> J[Pure composition metrics onto PoolWindowMetrics]
  J --> J2[Post-enrichment min_net_edge_rate gate]
  J2 --> K[sort_pool_snapshots by NetEdge or Apr]
  K --> L[Global limit, then table or JSON]
```

**Ambush lifecycle.** `ambush` owns pre-flight and mint, then delegates post-fill decisions to the existing depth-gated monitor. Expiry is the one new transition.

```mermaid
stateDiagram-v2
  [*] --> PreFlight
  PreFlight --> Blocked: no viable round-trip quote
  PreFlight --> Blocked: range overlaps spot
  PreFlight --> Resting: one-sided mint confirmed
  Resting --> Expired: expiry elapsed, spot never entered
  Resting --> Penetrating: spot crosses into range
  Penetrating --> ReboundArmed: 25% penetration reached
  Penetrating --> Closed: stop reached
  ReboundArmed --> Closed: rebound or stop
  Expired --> Closed: close and return deposit
  Blocked --> [*]
  Closed --> [*]
```

**Markout and net edge — the one formula both the ranking and the capital gate use.** This is the single owning statement of the computation; KTD5 names the choices inside it and U2 and U3 implement the stages. Ticks are log-price, so a tick delta must be converted to a fractional price move before it can meet a dollar fee figure. For a swap `s` with post-swap tick `t_s`, USD size `v_s`, and taker direction `d_s` (`+1` when the swap pushed tick up, `-1` when down), and `t_h` the post-swap tick of a **strictly later** swap at or before `s.timestamp + horizon` (if no such later swap exists inside the window, `s` is unscored for that horizon — never use `t_s` as `t_h`, which would yield zero markout and rank dormant pools as free):

```text
# Stage 1 — per swap, in ticks (U2)
markout_ticks(s, h) = -d_s * (t_h - t_s)

# Stage 2 — per swap, tick delta to fractional price move (U2)
markout_frac(s, h)  = 1.0001 ^ markout_ticks(s, h) - 1

# Stage 3 — pool totals over scored swaps only (U2)
markout_pnl_usd(h)  = sum( v_s * markout_frac(s, h) )      # signed; negative = LP lost
markout_ticks_avg(h) = sum( v_s * markout_ticks(s, h) ) / sum( v_s )   # diagnostic / hour buckets

# Stage 4 — the ranking key, a dimensionless rate (U3)
net_edge_rate = ( fees_usd + markout_pnl_usd(30m) ) / tvl_usd
```

`markout_ticks` and `markout_ticks_avg` are positive when price came back toward where the LP was filled, so the LP gained; negative when the taker kept being right. `markout_pnl_usd` carries that same sign in dollars, which is why Stage 4 **adds** it rather than subtracting — the loss case is already negative. `1.0001` is the Uniswap V3 tick base.

Three constraints the stages depend on:

- **The 30-minute horizon feeds `net_edge_rate`.** The 5- and 60-minute horizons stay diagnostics. Thirty minutes is long enough for arbitrage reversion to show and short enough that most swaps in a 24-hour window have a scoreable horizon.
- **`tvl_usd` is the denominator, not the operator's position size.** A concentrated position scales fee income and adverse selection by the same factor (see Problem Frame), so that factor cancels out of the ordering and pool TVL keeps the rate comparable across pools.
- **Scored swaps only (same rule as `t_h` above).** A one-shot print with silence through the horizon is unavailable for that swap, not zero markout — sparse micro-TVL pools must not rank as zero-loss. The scored-swap count is reported alongside each horizon's value; when the 30-minute horizon has no scored swaps, `net_edge_rate` is unavailable (R8).

### Sequencing

U1 through U5 are read-only and carry no capital risk; land them first and in order. U6 and U7 are independent of each other and may land in parallel with Select. U8 needs U6, U7, **and** Select (U1–U4) for the single-pool metrics re-fetch. U9 follows U8. U10 follows U8 and may land in parallel with U9. The Verification Contract's validation gate sits between U5 and any live use of U8–U10.

```mermaid
flowchart TB
  U1[U1 swap fetch] --> U2[U2 composition metrics]
  U2 --> U3[U3 net-edge ranking]
  U3 --> U4[U4 enrichment stage + screener surface]
  U4 --> U5[U5 reference walk + comparison]
  U4 --> U8[U8 ambush pre-flight + mint]
  U6[U6 one-sided guard] --> U8
  U7[U7 quote-only + sellability] --> U8
  U8 --> U9[U9 ambush monitoring + expiry]
  U8 --> U10[U10 entry evidence + episode accounting]
```

### System-Wide Impact

- **Screener JSON contract widens.** `PoolWindowMetrics` gains optional fields, and `--json` consumers see them. Additive; existing fields keep their names and meanings.
- **Default sort changes.** `--sort-by` gains `net-edge`. Shipped `#[default]` stays `apr` until a passing `apogee learn validate` flips it to `NetEdge`; `apr` remains selectable either way (R6 two-stage landing).
- **Shipped policy defaults change (pre- vs post-validation).** Pre-validation shipped defaults **keep** `min_gross_fee_apr_percent` and add an **active** `min_net_edge_rate = 0.0` post-enrichment filter (not optional in the shipped file; operator copies may still omit it because the field is `Option`). After a passing validation verdict, the same step that flips the default sort also removes the gross-APR floor. An operator's edited copy is unaffected until they pull the new defaults.
- **Learn ledger gains a third event tag.** Anything parsing `learn list --json` must tolerate an unrecognized `event` value. The single existing consumer is this repo's own CLI.
- **Graph billing rises.** Swap-level fetching is the dominant new query cost, bounded by the enrichment cap (KTD4).
- **OKX call surface widens** to a second aggregator endpoint under the same signing path.

### Risks & Dependencies

| Risk | Shape | Mitigation |
|---|---|---|
| Graph cost for a full enrichment run is prohibitive | Unmeasured; 24h Base-wide swap volume is ~200k rows | KTD4's cap bounds it; measure on the first real run and retune the cap before widening lookback |
| Markout conflates benign flow with low volatility | Both look like price returning | R3 and R4 as counterweights; R9 is the check that the combination predicts anything |
| A wrong reference walk manufactures false confidence | Silent; a plausible number that does not reflect reality | U5 is test-first against a hand-computed fixture, and the Goal Capsule makes disagreement a stop condition |
| Spot moves between the pre-flight read and the mint landing | The range straddles spot; the slippage-derived minimum then reverts the mint | Accepted: the revert is the backstop and costs gas only. R14 is a pre-flight check, not a guarantee |
| Expiry is lost on process death | No persistence; deferred in Scope Boundaries | Documented in the module doc; the operator is at the keyboard |
| OKX quote unavailable or geo-blocked | Blocks entry (R17), which is the intended direction | Failure is fail-closed; the VPN requirement is recorded in Dependencies |
| Quote-only sellability is not full token security | Execution-only honeypots, transfer blacklists, or post-entry policy changes can still strand inventory after a green pre-mint quote | v1 accepts residual for sub-$1k; fail-closed only on missing/bad/mismatched quotes; do not claim archived veto-list coverage |

---

## Implementation Units

| U-ID | Title | Key files | Depends on |
|---|---|---|---|
| U1 | Swap-level Graph fetch | `src/api/the_graph/uniswap_v3/{swaps,wire,parse,types}.rs`, `constants.rs` | — |
| U2 | Pure flow-composition metrics | `src/screening/flow.rs`, `src/screening/types.rs` | U1 |
| U3 | Net-edge ranking and policy gate | `src/screening/{metrics,policy}.rs`, `configs/screening/default.toml` | U2 |
| U4 | Enrichment stage and screener surface | `src/screening/service.rs`, `src/cli/commands/screener.rs` | U1, U2, U3 |
| U5 | Reference-position walk and ranking comparison | `src/learn/validate.rs`, `src/cli/commands/learn.rs`, `src/cli/app.rs` | U1, U2, U3, U4 |
| U6 | One-sided range guard in the shared open path | `src/dex/uniswap_v3/position_manager.rs`, `src/utils/helpers.rs` | — |
| U7 | Quote-only OKX path and sellability gate | `src/api/okx/{aggregator,types}.rs` | — |
| U8 | Ambush pre-flight and one-sided mint | `src/cli/commands/ambush.rs`, `src/cli/app.rs` | U1–U4, U6, U7 |
| U9 | Ambush monitoring with expiry | `src/dex/uniswap_v3/strategies/static_inactive.rs`, `src/utils/constants.rs` | U8 |
| U10 | Entry evidence and episode accounting | `src/learn/{types,store}.rs`, `src/cli/commands/learn.rs` | U8 |

### U1. Swap-level Graph fetch

- **Goal:** Fetch every swap for a given pool inside the pinned indexed window, with the same completeness guarantees the hourly fetch provides.
- **Requirements:** R1. Constrained by KTD1, KTD2.
- **Dependencies:** none
- **Files:**
  - `src/api/the_graph/constants.rs` — add the swaps GraphQL document, `POOL_SWAP_PAGE_SIZE`, `POOL_SWAP_MAX_PAGES`
  - `src/api/the_graph/uniswap_v3/wire.rs` — swap page wire types and a fixture page
  - `src/api/the_graph/uniswap_v3/parse.rs` — row parse into the normalized record
  - `src/api/the_graph/uniswap_v3/types.rs` — `PoolSwapRecord`
  - `src/api/the_graph/uniswap_v3/swaps.rs` — new module holding the pagination loop
  - `src/api/the_graph/uniswap_v3/mod.rs`, `src/api/the_graph/mod.rs` — exports
- **Approach:**
  1. Add a block-pinned query requesting `id`, `timestamp`, `tick`, `amountUSD`, `amount0`, `amount1`, `origin`, `logIndex`, filtered by `pool` and `timestamp_gte`, ordered by `id` ascending with `id_gt` cursoring — mirroring `POOL_HOUR_DATAS_QUERY`.
  2. Add `fetch_pool_swaps_with` taking an injectable page source, and a thin `fetch_pool_swaps` that binds it to the client, exactly as `fetch_pool_hours` does.
  3. Reuse `validate_page_meta` per page. Skip unparseable rows with a warning; fail on transport errors, meta mismatch, non-advancing cursor, and page cap (per KTD1).
  4. Derive taker direction on parse from the sign of `amount0`, so downstream metrics never re-derive it. Uniswap V3 pool balance deltas: positive `amount0` means the pool received token0 (zeroForOne), so tick moves **down** (`d_s = -1`); negative `amount0` means tick moves **up** (`d_s = +1`).
- **Patterns to follow:** `fetch_pool_hours_with` in `src/api/the_graph/uniswap_v3/fetch.rs` for the loop, cursor check, and cap; `parse_pool_hour_row` for lenient row parsing; `fixture_page` in `wire.rs` for offline test data.
- **Execution note:** Build the fixture page first and drive the loop from it; no live gateway call belongs in the test suite.
- **Test scenarios:**
  - Short page stops pagination after one request.
  - A full page followed by a non-advancing cursor fails with a message naming the cursor.
  - Exceeding the page cap fails rather than returning partial rows.
  - A page whose `_meta` deployment differs from the pinned meta fails.
  - An unparseable row (bad address, non-finite USD) is skipped while valid rows in the same page survive.
  - A page of entirely unparseable rows yields an empty success, not an error.
  - Transport failure fails the fetch.
  - Taker direction parses as **down-tick** for a positive `amount0` and **up-tick** for a negative one (Uniswap V3 zeroForOne).
- **Verification:** `cargo test --locked` covers the new module offline; a manual single-pool fetch against Base returns rows whose timestamps fall inside the window.

### U2. Pure flow-composition metrics

- **Goal:** Turn a pool's swap stream into markout at three horizons, flow imbalance, address diversity, and hour-of-day markout buckets, with unavailability represented rather than defaulted.
- **Requirements:** R2, R3, R4, R5, R8. Constrained by KTD3, KTD13.
- **Dependencies:** U1
- **Files:**
  - `src/screening/flow.rs` — new module, pure functions only
  - `src/screening/types.rs` — extend `PoolWindowMetrics` with optional composition fields
  - `src/screening/mod.rs` — exports
- **Approach:**
  1. Sort the stream by `(timestamp, logIndex)` once (KTD2), then compute all metrics in one pass per horizon.
  2. Implement Stages 1 through 3 of the formula in High-Level Technical Design. Return both `markout_pnl_usd` (the dollar-denominated input U3 needs) and `markout_ticks_avg` (the diagnostic and hour-bucket value) per horizon — the tick-to-fraction conversion happens per swap, before weighting, never on the averaged tick figure. Horizons are named constants at 5, 30, and 60 minutes.
  3. A swap whose horizon exceeds the window end is excluded from that horizon's sums; carry the scored-swap count alongside each horizon's value so a thin sample is visible.
  4. Every output is `Option`, `None` when the input cannot support it (empty stream, zero total size, no scored swaps) — never `0.0` (R8).
  5. Report address diversity as distinct-origin count, swaps per origin, and the share of window volume attributable to the single most active initiating address (R4); do not feed any of these into ranking (KTD13).
- **Patterns to follow:** `aggregate_pool_hours` in `src/screening/metrics.rs` for pure-function shape, window validation, and `ensure_finite`; `PoolWindowMetrics`'s existing `Option<f64>` fields for the unavailability idiom.
- **Execution note:** Implement test-first against hand-computed fixtures — these numbers are the plan's whole thesis and a plausible-but-wrong formula is the main risk.
- **Test scenarios:**
  - Covers AE4. A stream shorter than the 60-minute horizon reports that horizon as unavailable while the 5-minute horizon still resolves.
  - Full mean reversion (price returns exactly to the pre-swap tick) yields positive markout for the LP.
  - Sustained one-directional drift yields negative markout.
  - Markout is size-weighted: one large adverse swap outweighs several small favorable ones.
  - A hand-computed fixture pins the tick-to-fraction conversion and the resulting `markout_pnl_usd` to exact expected values.
  - The conversion is applied per swap before weighting, not to the averaged tick figure. A stream mixing large and small tick moves produces a `markout_pnl_usd` that differs from converting `markout_ticks_avg`, and the test asserts the per-swap value.
  - Both taker directions produce correctly signed markout for the same tick path.
  - Flow imbalance is 0 for perfectly balanced two-sided volume and 1 for one-directional volume.
  - Distinct-origin count, swaps-per-origin, and top-origin volume share are correct when one address dominates.
  - Hour-of-day buckets place swaps in UTC hours and leave hours with no scored swaps unavailable rather than zero.
  - An empty stream yields all-unavailable metrics and no panic.
  - A stream whose total size is zero yields unavailable rather than a division by zero.

### U3. Net-edge ranking and policy gate

- **Goal:** Compute net edge, make it a first-class sort key, demote gross APR to a displayed diagnostic, ship an active `min_net_edge_rate` starter with this unit (R7), and keep APR as the sort default until a passing validation flips `#[default]` to NetEdge (R6 landing split).
- **Requirements:** R6, R7. Constrained by KTD5.
- **Dependencies:** U2
- **Files:**
  - `src/screening/metrics.rs` — `PoolSortBy::NetEdge` variant, sort arm (default stays `Apr` until the validation gate records a pass; then flip `#[default]` to `NetEdge`)
  - `src/screening/types.rs` — `net_edge_rate` on `PoolWindowMetrics`
  - `src/screening/policy.rs` — optional `min_net_edge_rate` field, validation, and starter constant documentation
  - `configs/screening/default.toml` — keep `min_gross_fee_apr_percent` until the post-validation sort flip; ship `min_net_edge_rate = 0.0` (window rate, not APR percent) enabled as a post-enrichment filter; field type remains `Option<f64>` for operator files that omit it
  - `README.md` — `--sort-by` values, the new columns, the policy change, and the post-validation default-sort + APR-floor flip
- **Approach:**
  1. Implement Stage 4 of the formula in High-Level Technical Design: add U2's 30-minute `markout_pnl_usd` to window fees and divide by window TVL (KTD5). `None` when fees, TVL, or the 30-minute markout is unavailable, or when TVL is not positive.
  2. Add the `NetEdge` sort arm using `cmp_optional_f64_desc` so unavailable values sort last, then keep the existing fees and `PoolKey` tie-breaks.
  3. Keep `#[default]` on `Apr` while net-edge is unvalidated; `NetEdge` is selectable via `--sort-by net-edge`. After `apogee learn validate` records a passing verdict, flip the shipped default to `NetEdge` **and** remove `min_gross_fee_apr_percent` from shipped defaults (R6/R7 landing split). Until that flip, the gross-APR floor continues to gate the full table, including unenriched and non-Base survivors.
  4. Add `min_net_edge_rate` as `Option<f64>` with shipped starter **0.0** (window rate: fees must at least cover 30m markout PnL). U3 owns the field and validation; **U4** wires the post-enrichment apply in `service.rs` (U3 does not edit the pipeline order).
  5. Retune the starter after the first validation run; zero is a deliberate uncalibrated floor, not a neutral default for missing metrics (R8 still applies).
- **Patterns to follow:** the existing `PoolSortBy` arms and `cmp_optional_f64_desc` in `src/screening/metrics.rs`; the optional-gate shape of `min_fees_tvl_ratio` in `src/screening/policy.rs` and `src/screening/filter.rs`.
- **Test scenarios:**
  - Net edge assembles from a hand-computed fee rate and markout dollar total to an exact expected rate.
  - A negative `markout_pnl_usd` reduces net edge below the plain fee rate, and a positive one raises it above — proving the term is added, not subtracted.
  - Net edge is unavailable when the 30-minute markout is unavailable, even though the 5-minute horizon resolved.
  - Net edge is unavailable when TVL is not positive, rather than dividing by zero.
  - Pools with a net-edge value sort ahead of pools where it is unavailable.
  - Two pools with equal net edge fall back to fees, then to pool key.
  - Pre-validation default sort remains APR; `--sort-by net-edge` ranks by net edge.
  - `--sort-by apr` still reproduces the old ordering after the default flips.
  - A policy file omitting the net-edge gate loads and applies no net-edge filtering.
  - A non-finite or non-positive TVL net-edge input is rejected at validation rather than ranked.
  - Shipped pre-validation `default.toml` keeps the gross-APR floor and has uncommented `min_net_edge_rate = 0.0`.
  - A pool where fees exactly offset `markout_pnl_usd` yields net edge of zero (not unavailable).

### U4. Enrichment stage and screener surface

- **Goal:** Wire the swap fetch and composition metrics into discovery behind a cost cap, and surface the new metrics in both output modes.
- **Requirements:** R1, R5, R6, R8. Constrained by KTD4.
- **Dependencies:** U1, U2, U3
- **Files:**
  - `src/screening/service.rs` — enrichment stage between `filter_snapshots` and the sort; post-enrichment `min_net_edge_rate` apply; injectable swap-fetch closure alongside the existing meta and hours closures
  - `src/screening/policy.rs` — `enrichment_cap = 50`, micro-TVL band constants, enrichment concurrency
  - `src/cli/commands/screener.rs` — table columns and the stderr note
  - `configs/screening/default.toml`, `README.md` — the cap, band, concurrency, and the new columns
- **Approach:**
  1. Order filtered survivors **inside** the micro-TVL band `[20_000, 500_000]` USD first, then by window volume descending within band, then out-of-band survivors by volume; take up to `enrichment_cap = 50` (KTD4). Pools past the cap keep unavailable composition metrics and rank last under NetEdge sort.
  2. Emit a stderr line naming how many survivors were not enriched whenever the cap bites — no silent truncation.
  3. Run swap enrichment only for Base snapshots (Key Decision: Base only for v1). Non-Base survivors keep unavailable composition metrics and may be counted separately on stderr.
  4. Fetch swaps for taken pools concurrently under `ENRICHMENT_CONCURRENCY = 8` — pinned to the same `meta.block_number` the hourly fetch used so the whole run describes one indexed block.
  5. After metrics attach, apply the optional `min_net_edge_rate` policy gate owned by U3; then sort. Pre-enrichment filters remain junk + non-composition gates only (including the retained gross-APR floor until the post-validation flip).
  6. Add `NET_EDGE`, `MARKOUT_30M`, `IMBALANCE`, and `ORIGINS` columns to the table; the full horizon set and hourly buckets go to `--json` only, to keep the table scannable.
  7. A per-pool swap-fetch failure degrades that pool to unavailable metrics with a warning; it does not fail the chain.
  8. Expose a shared single-pool composition attach helper (lookback/pin defaults, Base-only, swap fetch + U2 + net_edge Stage 4) for U5 and U8 to reuse — no second discovery stack.
- **Patterns to follow:** `discover_pools_with`'s injectable-fetcher shape in `src/screening/service.rs`; `format_pools_count` and the existing stderr-count convention in `src/cli/commands/screener.rs`; the per-chain partial-success handling already in `merge_and_rank_snapshots_with_errors`.
- **Test scenarios:**
  - With survivors above the cap, only the highest-priority (micro-TVL band, then volume) pools are enriched and the rest report unavailable metrics.
  - The stderr note fires with the correct un-enriched count when the cap bites, and does not fire when it does not.
  - Non-Base survivors are not swap-enriched and report unavailable composition metrics.
  - Post-enrichment net-edge gate drops a pool below the floor and keeps one exactly at it; pools without composition metrics are not filtered by net edge.
  - In-band pools are enriched before out-of-band pools when the cap binds.
  - A swap-fetch failure for one pool leaves that pool unavailable and the run successful.
  - All enrichment fetches use the same pinned block as the hourly fetch.
  - Table output includes the new columns and renders unavailable values as `N/A`.
  - JSON output carries every horizon and the hourly buckets.
  - An empty survivor set skips enrichment without error.

### U5. Reference-position walk and ranking comparison

- **Goal:** Score pools by walking a fixed reference range through a later window's swap stream, then report whether net edge ranks better against that score than gross APR does.
- **Requirements:** R9, R10, R11. Constrained by KTD12.
- **Dependencies:** U1, U2, U3, U4
- **Files:**
  - `src/learn/validate.rs` — pure walk, inventory math, Spearman comparison, min_pools gate
  - `src/learn/mod.rs` — exports
  - `src/cli/commands/learn.rs` — a `validate` subcommand (`async` handle)
  - `src/cli/app.rs` — `Commands::Learn` awaits the async handle (mirror Screener)
  - `README.md` — the new subcommand
- **Approach:**
  1. Pure walk outcome (parallel to the markout formula block): fix unit liquidity `L = 1` at range placement. Evolve token0/token1 with standard Uniswap V3 position amount updates as post-swap tick crosses the range. Value inventory in token1 (or last mid) at window start and end. `fees_attributed_usd = window_fees_usd * in_range_volume_share` (no active-liquidity share). `outcome_score = fees_attributed_usd + inventory_pnl_usd` (signed) is the Spearman target.
  2. Place the range at ±5% around spot at the scoring window's start, snapped to tick spacing (KTD12). Start spot is the post-swap tick of the last swap at or before the scoring window's start; tick spacing comes from fee-tier → spacing map (or pool `tickSpacing` RPC).
  3. Thin runner reuses U4's shared discovery/enrichment entry points with window overrides — **not** a second full discover implementation. Base only; ranking window `[tip−48h, tip−24h)`, scoring window `[tip−24h, tip)`. Rank by U3's `net_edge_rate` and by gross APR; score with `outcome_score`. Report **Spearman** rho per ranking plus covered pool count (R11); refuse a statistic below `VALIDATE_MIN_POOLS = 20`.
  4. **Validation policy is independent of shipped defaults (owns R12 integrity).** The runner builds its own policy for the candidate screen: **both** `min_gross_fee_apr_percent` and `min_net_edge_rate` are **off** (`None` / disabled), regardless of `configs/screening/default.toml`. Junk floors (min TVL, volume, etc.) and Base-only still apply. Rationale: retaining the 50% APR floor would compare net edge to APR only among pools APR already liked, attenuating disagreement and deleting the low-APR set where the two rankings diverge; an active `min_net_edge_rate = 0.0` would drop negative net-edge pools and censor the metric's strongest adverse predictions. Neither bias is acceptable for a capital gate.
  5. **Enrichment for validation.** Prefer the micro-TVL band `[20_000, 500_000]` first (same band as interactive — the verdict is specifically about that operating universe, not all Base pools). Use `VALIDATE_ENRICHMENT_CAP = 100` (higher than interactive `enrichment_cap = 50`) so dual-window scoreability can still meet `VALIDATE_MIN_POOLS = 20` after attrition; document the effective sample size in the command output.
  6. Read-only throughout: no wallet, no signing, no position calls (R9).
- **Patterns to follow:** the pure-function-plus-thin-runner split used by `src/dex/uniswap_v3/strategies/static_active.rs`; `src/screening/metrics.rs` for window validation and finiteness checks; `src/cli/commands/learn.rs` for subcommand and `--json` shape.
- **Execution note:** Write the walk test-first against a hand-computed fixture where in-range time, fee share, and inventory change are all checkable by hand. A subtly wrong walk is worse than none — the Goal Capsule makes disagreement a stop condition.
- **Test scenarios:**
  - A price path entirely inside the range credits the full window fee share.
  - A path entirely outside the range credits zero fees and still reports inventory change.
  - A path that exits and re-enters credits only the in-range volume share.
  - A one-directional path leaves the reference position holding the depreciated side, and inventory change reflects it.
  - A pool with no swaps in the scoring window is reported as unscoreable, not as zero outcome.
  - The comparison reports sample size, and refuses to report a statistic below a minimum pool count rather than emitting a meaningless correlation.
  - Ranking and scoring windows never overlap.
  - The command opens no position and constructs no wallet.
  - The validate runner applies neither `min_gross_fee_apr_percent` nor `min_net_edge_rate`, even when those gates are set in the shipped default policy fixture.
  - A low-APR pool and a negative-net-edge pool both remain in the candidate set when junk floors alone are satisfied.
- **Verification:** `apogee learn validate` on Base history prints both rank statistics, the covered pool count, and notes that edge gates were disabled for the run; the walk's fixture test agrees with hand-computed values.

### U6. One-sided range guard in the shared open path

- **Goal:** Refuse a single-token mint whose range is not entirely on the intended side of spot, before any transaction is submitted.
- **Requirements:** R14. Constrained by KTD7.
- **Dependencies:** none
- **Files:**
  - `src/utils/helpers.rs` — a pure side-classification helper
  - `src/dex/uniswap_v3/types.rs` — an intended-side field on the open params
  - `src/dex/uniswap_v3/position_manager.rs` — the guard in `open_position` after tick snapping
- **Approach:**
  1. Add a pure helper classifying a snapped `(tick_lower, tick_upper)` against the pool tick as entirely below, entirely above, or straddling.
  2. In `open_position`, after the existing snap and the existing `tick_lower >= tick_upper` check, reject when an intended side was declared and the snapped range does not match it. The error names the overlap (AE1).
  3. Leave two-sided opens unaffected: with no intended side declared, behavior is unchanged.
- **Patterns to follow:** the existing sequential `bail!` guards in `open_position`; `should_trigger_stop_loss` in `src/utils/helpers.rs` for pure tick-comparison helpers with both orderings tested.
- **Execution note:** Test-first — this is a guard whose whole value is rejecting the case that otherwise reverts on-chain.
- **Test scenarios:**
  - Covers AE1. A range straddling the pool tick is rejected when a side was declared, with a message naming the overlap.
  - A range entirely below the pool tick passes when the declared side is the below side.
  - A range entirely above passes when the declared side is the above side.
  - A range entirely below is rejected when the declared side is above.
  - Snapping that moves a boundary across the pool tick is caught after snapping, not before.
  - A range touching the pool tick exactly at a boundary is classified deterministically and the choice is asserted.
  - With no declared side, a straddling range still opens, preserving current two-sided behavior.

### U7. Quote-only OKX path and sellability gate

- **Goal:** Answer "could this token be sold at this notional" without approving a spend or submitting a transaction.
- **Requirements:** R17. Constrained by KTD8, KTD9.
- **Dependencies:** none
- **Files:**
  - `src/api/okx/types.rs` — quote request params and response shape
  - `src/api/okx/aggregator.rs` — a quote-only method and the round-trip sellability check
  - `src/utils/constants.rs` — `SELLABILITY_RETENTION_FLOOR = 0.97`
- **Approach:**
  1. Add quote params carrying chain index, both tokens, and amount — no wallet address, no slippage — and call the aggregator's quote endpoint through the existing signed `get_one`.
  2. Do not call `approve_if_needed` and do not build or send a transaction. This is the one behavioral difference from `execute_swap` that matters.
  3. Compose a round-trip check: quote settlement-to-token at the intended notional, then token-to-settlement at the quoted output, and pass only when both legs quote and retention clears the floor (KTD9).
  4. A missing quote, a non-2xx response, or a zero output is a fail-closed block, not a warning.
  5. After each leg, require parsed chain index and token addresses to match the request and a positive finite output amount; fail closed on mismatch (mirror swap-path response rigor without approving or submitting).
  6. Residual (document in module comments / Risks): a green quote is necessary but not sufficient against execution-only transfer failures and post-entry policy changes; v1 accepts that residual for sub-$1k episodes.
- **Patterns to follow:** `execute_swap` in `src/api/okx/aggregator.rs` for params assembly and response parsing, minus the approval and send legs; the `QueryParams` / `build_query_string` trait in `src/api/okx/client.rs`; the signing test in `src/api/okx/client.rs` that asserts the exact signed path.
- **Test scenarios:**
  - Quote params serialize into the expected ordered query string and sign over the exact path used.
  - A both-legs-quoted round trip above the retention floor passes.
  - Retention exactly at the floor passes; just below it fails.
  - A missing or zero output amount on either leg fails closed.
  - A non-2xx aggregator response fails closed with the reason surfaced.
  - A quote response whose chain or token fields disagree with the request fails closed.
  - The quote path issues no approval and builds no transaction.

### U8. Ambush pre-flight and one-sided mint

- **Goal:** One command that runs the sellability gate, validates the range is fully off spot, and mints one-sided. Entry-evidence ledger types and the mint-time write are owned by U10 (R18).
- **Requirements:** R13, R17. Constrained by KTD6, KTD7.
- **Dependencies:** U1, U2, U3, U4, U6, U7
- **Files:**
  - `src/cli/commands/ambush.rs` — new command
  - `src/cli/commands/mod.rs`, `src/cli/app.rs` — registration and service requirements
  - `README.md` — local usage only (no makefile deploy target; remote packaging is deferred unattended work)
- **Approach:**
  1. Take chain, pool address, side, price bounds, amount, and expiry. Resolve which token funds the position from the side and the pool's token order, so the operator passes one amount rather than deciding token0 versus token1.
  2. Before mint, call U4's shared single-pool composition helper for the target pool: pool-scoped swap fetch (U1) plus a **pool-filtered** hour/TVL fetch for `fees_usd` and `tvl_usd` over the lookback (add a thin Graph query if missing — do not run full multi-pool discovery per mint). Compose net edge via U2/U3 Stage 4. If metrics are unavailable, block unless `--allow-missing-metrics`; that flag still appends an evidence event with `None` composition fields and a reason (R8-style), never silently omits the event.
  3. Run the sellability gate (U7) on the notional a full fill would leave held — for a one-sided deposit that is approximately the deposit itself. Block before any transaction on failure (AE3).
  4. Open through the shared path with the intended side declared, so U6's guard applies.
  5. On mint success, hand off to U10's evidence append (and print the token id and resolved boundaries as prices).
  6. Require OKX credentials up front, matching how strategies already declare their service needs.
- **Patterns to follow:** `src/cli/commands/screener.rs` for command shape and validation-before-work; the strategy commands' `OkxRequirement::Required` declaration and startup logging; `open_position`'s human-price-to-tick conversion.
- **Test scenarios:**
  - Covers AE3. A pool whose token fails the sellability gate blocks entry before any transaction, naming the missing quote.
  - Side plus pool token order resolves the funding token correctly for both orderings.
  - A non-finite, zero, or negative amount is rejected at parse time.
  - A non-finite or inverted price range is rejected before any chain call.
  - The declared side reaches the open path so a straddling range is refused (U6's guard).
  - Missing OKX credentials fail at startup rather than after the mint.
  - `--help` renders the command with every flag.

### U9. Ambush monitoring with expiry

- **Goal:** Watch a resting ambush, close it when expiry elapses without a fill, and hand a filled one to the existing rebound logic.
- **Requirements:** R15, R16. Constrained by KTD10.
- **Dependencies:** U8
- **Files:**
  - `src/dex/uniswap_v3/strategies/static_inactive.rs` — expiry in the idle state, decision function and runner, module doc
  - `src/utils/constants.rs` — `AMBUSH_DEFAULT_EXPIRY` = 24 hours
  - `src/cli/commands/ambush.rs` — attach monitoring after mint; ambush passes `Some(default)` when the operator omits expiry
  - `src/cli/commands/chain.rs`, `README.md` — the expiry flag on the existing strategy (`StrategyCommands::StaticInactive`); strategy keeps expiry optional/`None` for wait-forever
- **Approach:**
  1. Extend the pure decision function with elapsed-time input and an expiry close reason that fires only from the idle state — once spot has entered the range, the existing penetration and rebound logic owns the outcome (KTD10).
  2. Precedence: stop-loss and rebound exits keep priority over expiry, so a fill in the same poll as expiry is managed rather than abandoned.
  3. Named constant `AMBUSH_DEFAULT_EXPIRY` = 24 hours. Ambush defaults to that constant; the standalone strategy command keeps expiry optional so omitting it preserves wait-forever.
  4. **Idle-expiry close path:** decrease liquidity, collect, and burn **without** `swap_collected_volatile`, returning the deposited token as-is (AE2 / gas-only cost). Keep the existing swap-on-close path only after penetration/handoff when volatile inventory must settle. Name the call site (close flag or manager method) and test both token orderings.
  5. Document in the module doc that expiry is best-effort while the process lives, since strategy state is not persisted.
- **Patterns to follow:** the existing `Idle → Active(disabled) → Active(enabled) → Close` decision function and its pure-function tests in `static_inactive.rs`; the 180-second poll and `ctrl_c` select in the other strategy runners.
- **Execution note:** Extend the existing decision-function test module rather than adding a parallel one; the state machine's coverage is already table-shaped.
- **Test scenarios:**
  - Covers AE2. Idle with elapsed time past expiry closes with an expiry reason.
  - Idle just short of expiry waits.
  - Once active, elapsed time past expiry does not close — penetration logic owns it.
  - A stop-loss breach in the same sample as expiry closes for the stop reason, not expiry.
  - A rebound trigger in the same sample as expiry closes for the rebound reason.
  - With no expiry configured, an idle position waits indefinitely.
  - Both token orderings behave identically for the expiry path.

### U10. Entry evidence and episode accounting

- **Goal:** Record why an episode was entered and what it cost, so Learn has enough to analyze without reconstructing chain state.
- **Requirements:** R18, R19. Constrained by KTD11.
- **Dependencies:** U8
- **Files:**
  - `src/learn/types.rs` — an evidence event variant, gas on the open and close records, settlement delta on close
  - `src/learn/store.rs` — append and read the new variant
  - `src/cli/commands/ambush.rs` — mint-success call site that appends the evidence event with metrics gathered in U8 pre-flight
  - `src/cli/commands/learn.rs` — join evidence onto listed trades
  - `src/dex/uniswap_v3/position_manager.rs` (or existing learn hooks) — gas and settlement-delta capture on open/close paths
  - `README.md` — the ledger's event set
- **Approach:**
  1. Add a third `TradeEvent` variant keyed by the existing `{chain}:{token_id}` trade id, carrying the net-edge and composition values that justified entry (KTD11). U10 owns the type/store and the ambush mint-success write; U8 supplies the measured metrics payload.
  2. Add gas used to the open and close records from the transaction outcomes already available. Capture settlement-token balance delta as wallet settlement balance **after the full close path returns** minus balance **immediately before close is entered** (covers no-swap unfilled-ambush expiry and paths that do swap; the swap's quoted output alone understates what landed).
  3. Preserve the existing failure contract: a ledger write failure never reverses a completed capital operation, logs loudly on stderr, and honors the strict-mode exit flag.
  4. `learn list` joins evidence onto the matching trade; a trade with no evidence event still lists.
- **Patterns to follow:** the `#[serde(tag = "event")]` enum in `src/learn/types.rs`; the append-only write and error handling in `src/learn/store.rs`; `log_learn_after_capital` at the position-manager call sites.
- **Test scenarios:**
  - An evidence event round-trips through serialization with its `event` tag.
  - Reading a ledger containing all three event types yields all of them.
  - An unrecognized `event` value in an existing ledger line does not abort the read.
  - `learn list` joins evidence to the matching trade id and lists trades lacking evidence.
  - A ledger write failure after a successful mint returns success on the capital path and logs on stderr.
  - Strict mode exits non-zero after printing the success output, not before.
  - Gas from both open and close is recorded, and settlement delta on close is present (including no-swap idle-expiry closes).
  - An evidence event with unavailable composition fields still serializes when `--allow-missing-metrics` was used.

---

## Verification Contract

| Gate | Command | Applies to |
|---|---|---|
| Format, lint, tests, release build | `make check` | Every unit |
| Offline unit tests | `cargo test --locked --all-targets` | Every unit |
| Screener runs read-only end to end | `apogee screener --chain base --limit 20` | U4 |
| New metrics present in JSON | `apogee screener --chain base --limit 5 --json` | U2, U4 |
| Old ordering still reachable | `apogee screener --chain base --sort-by apr` | U3 |
| Validation harness produces a verdict | `apogee learn validate --chain base` | U5 |
| Command surfaces parse | `apogee ambush --help`, `apogee learn validate --help` | U8, U5 |
| RPC and credentials healthy | `apogee doctor --chain base` | U6–U10 |

**Validation gate (owns R12).** No capital may be committed against net-edge ranking until `apogee learn validate` reports net edge outranking gross fee APR on the validation window, with the covered pool count stated. The validate run must use U5's own policy (both edge gates off — see U5) so the comparison is not restricted to APR's picks or censored of negative net edge. This is a verification condition and a done criterion, not a code interlock — U8 does not refuse to run on its basis. **Before trusting a pass with money:** resolve the Open Question on walk geometry vs ambush payoff shape (two-sided ±5% walk does not by itself license one-sided fill-or-expire PnL).

**Capital rehearsal before real size (U8–U10).** Place one ambush at minimum size on a pool that passed the sellability gate, confirm the mint lands one-sided, let it expire unfilled, and confirm the deposit returns with gas as the only cost. Then confirm the ledger holds an evidence event, an open, and a close for that trade id.

---

## Definition of Done

**Global**

- Every requirement R1–R19 is either implemented by a unit, explicitly deferred in Scope Boundaries, or owned as a Verification Contract condition (R12 / KTD14).
- `make check` passes: `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets --all-features -- -D warnings`, `cargo test --locked --all-targets`, `cargo build --locked --release`.
- No test requires a funded wallet, a live RPC endpoint, or real API credentials.
- The validation gate above has been run and its verdict recorded, before any capital is committed on net-edge ranking.
- `README.md` reflects the new command, the new `--sort-by` default and values, the new columns, the policy change, and the ledger's event set.
- Dead ends are removed. A long run accumulates abandoned approaches — half-built metric variants, unused helpers, commented experiments. None of that is in the final diff.

**Per unit**

- U1: fixture-driven pagination tests cover short page, non-advancing cursor, page cap, meta mismatch, dirty rows, and transport failure.
- U2: every metric agrees with a hand-computed fixture — including the tick-to-fraction conversion and `markout_pnl_usd` — and unavailability is represented as `None` in every degenerate case.
- U3: net edge computes exactly as the High-Level Technical Design formula specifies; `NetEdge` is selectable immediately and becomes the shipped default only after the validation gate passes (when the gross-APR floor is also removed); gross APR remains selectable; shipped defaults include `min_net_edge_rate = 0.0` while the field type stays optional for operator overrides.
- U4: enrichment cap 50 and micro-TVL band order bound query volume; Base-only enrichment; post-enrichment net-edge gate is wired here; shared single-pool helper exists for U5/U8; one pool's fetch failure does not fail the run.
- U5: the walk and `outcome_score` agree with a hand-computed fixture; Spearman uses that score; comparison refuses a statistic below `VALIDATE_MIN_POOLS = 20`; runner reuses U4 discovery helpers with **both edge gates off** and `VALIDATE_ENRICHMENT_CAP = 100`; output states the sample is band-prioritized micro-TVL.
- U6: a straddling range is refused after snapping when a side is declared, and two-sided opens are unchanged.
- U7: the quote path issues no approval and sends no transaction, and every failure mode is fail-closed.
- U8: the sellability gate blocks before any transaction, the funding token resolves correctly for both token orderings, and pre-flight gathers composition metrics for U10 (or requires `--allow-missing-metrics`).
- U9: expiry fires only from idle (24h default on ambush), loses precedence to stop and rebound exits, idle-expiry close skips the volatile swap (AE2), and expiry is documented as best-effort across restarts.
- U10: all three event types round-trip; settlement delta covers no-swap expiry; a ledger write failure never reverses a completed capital operation.

## Deferred / Open Questions

### From 2026-07-29 review

- **Validation geometry may not match ambush PnL — resolve before capital, not after** — Planning Contract / KTD12 and U5 vs ambush posture (P1, adversarial; elevated pre-capital)

  The capital gate scores a continuous ±5% two-sided reference LP, then capital is committed to one-sided fill-or-expire ambushes with rebound handoff. Those geometries have different payoff shapes: a green U5 verdict does **not** straightforwardly license the thing you would actually fund. **Do not treat R12 as money-ready until this is resolved.** Choose one: (a) extend U5/KTD12 with an ambush-shaped score (one-sided resting range, fill-or-expire over the configured horizon, optional rebound path) as the primary comparative outcome, or (b) document explicitly why the two-sided walk is a sufficient *predictor* of ambush outcomes and what falsifying live evidence reopens the gate. Implementation of U1–U5 may proceed; live net-edge capital after a pass must not.

- **Subgraph USD size weights on thin tokens** — Dependencies / U1–U2 size weighting (P1, adversarial, confidence 75)

  Markout and related aggregates are size-weighted by indexed USD amounts. Thin Base tokens often have unreliable USD pricing in subgraph data, so a few mispriced prints can dominate pool aggregates and the capital gate. Decide whether to weight by pool-native notional (or another native size) with an explicit fallback when USD is missing or non-finite.

- **Sellability not rechecked after fill** — Ambush resolution / U9 / R17 (P2, security-lens, confidence 75)

  Sellability runs only before mint; an ambush can rest until expiry while exit conditions change. On penetration, control hands off holding filled inventory with no planned re-quote. Decide whether to re-run sellability on first penetration (warn / confirm) or explicitly accept stale pre-mint sellability for v1 in Risks.
