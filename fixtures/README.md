# fixtures/

Committed test data so tests never touch a live map service or trainer
(implementation-plan §2 task 3, §4.3, §10).

| Directory | Contents | When |
|---|---|---|
| `ftms/` | Bluetooth FTMS byte-layout notes and test vectors (spike A prep) | now |
| `village/` | hand-built graph: ~2 km of roads, roundabout, dead end, one-way, bridge over a crossing road, named hill | Stage 1 |
| `scripts/` | scripted rides: `hill-loop.toml`, `dead-end.toml`, `roundabout.toml`, `fault-disconnect.toml` | Stage 1 |
| `gpx/` | GPX files for matching tests: flat loop, mountain route, unmatched section, multi-segment, not starting at home | Stage 4 |
| `maps/` | OSM fixture extracts for graph-build rules: bridge, roundabout, dual carriageway, dead end, one-way pair | Stage 2 |