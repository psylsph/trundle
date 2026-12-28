# Village fixture

Hand-built area for scripted rides and navigation tests (implementation-plan
§11 Task 4). Nothing here is fetched from a live map service — the graph is
built in `crates/ride-cli/src/village.rs` and written to `pack.bin`, so CI and
golden traces stay offline and deterministic.

## What is in the village

| Piece | Where | Why |
| --- | --- | --- |
| Named hill | `S_MID_ROUNDABOUT` (50 → 70 m over 200 m) | gradient follow and climb physics |
| Roundabout | node 2, where Cross Road meets Hill Lane | exit ranking, one-way and U-turn rules |
| Dead-end stub | `S_MID_DEADEND` ("Court") and the south arm | auto U-turn at a dead end |
| One-way | `S_TOE_NORTH` ("Top Lane", toe → north) | one-way respect in nav |
| Bridge | `S_NORTH_ROUNDABOUT`, `S_ROUNDABOUT_SOUTH` (layer +1) | crossing road without a junction |

Coordinates are plain local metres on a 200 m grid around (400000, 370000);
the graph stores BNG but nothing needs real OSGB values.

## Files

- `pack.bin` — bincode `AreaPack` (graph + elevation profiles + home anchor).
  Rebuild with `cargo run -p ride-cli -- build-village`.
- `hill-loop.toml` — the scripted ride: climb the hill, left turn onto the
  bridge at the roundabout, a power change, a four-second radio disconnect,
  a sprint, and a distance expectation.

## Running

From the repo root:

```sh
cargo run -p ride-cli -- build-village            # writes pack.bin
cargo run -p ride-cli -- run fixtures/village/hill-loop.toml
cargo run -p ride-cli -- run fixtures/village/hill-loop.toml --json
```

`run` prints the summary line, or the per-second trace as JSON with `--json`.
Relative `area` paths in a script resolve against the script's own directory.
A fixed `seed` in the script makes the trace identical run to run (§10); the
integration test in `crates/ride-cli/tests/scripted.rs` checks exactly that.