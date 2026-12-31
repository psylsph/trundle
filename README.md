# Trundle

![CI](https://github.com/psylsph/trundle/actions/workflows/ci.yml/badge.svg)
[![Release](https://img.shields.io/github/v/release/psylsph/trundle?sort=semver)](https://github.com/psylsph/trundle/releases/latest)
[![Buy Me a Coffee](https://cdn.buymeacoffee.com/buttons/v2/default-blue.png)](https://www.buymeacoffee.com/psylsph)

**[psylsph.github.io/trundle](https://psylsph.github.io/trundle)** — screenshots and downloads.

**Ride the roads round home on your turbo trainer.**

Trundle is a desktop app that connects to a **Wahoo KICKR CORE** over Bluetooth
and makes the trainer's resistance follow the real gradient of the road in
front of you. Set home once, then pedal out and roam the real streets around
you — your known hills arrive at the right moment, at the right effort.

Built with Tauri 2 (Rust + Svelte 5), MapLibre and OpenStreetMap. Runs on
Windows, macOS and Linux. No accounts, no servers, no multiplayer — your
rides and map data stay on your machine.

## What it does

- **Real roads, real gradients** — an OpenStreetMap road graph with elevation
  from 1 m LIDAR (Environment Agency data in England), cleaned and graded.
- **Gradient feel** — a slider decides how much of the true hill the trainer
  gives you: 100 % is the real gradient, the default is a gentler 50 %.
- **Free rides** — choose a direction at every junction, U-turn at the edge of
  the map, and *take me home* routes you back.
- **Made-up routes** — pick a distance, how hilly and loop or one way, and any
  places it should pass.
- **GPX** — load a route and follow it, or leave it at any time.
- **Ride recording** — every ride is logged at 1 Hz, survives a crash, and
  exports as FIT (Strava accepts it).
- **Test mode** — no trainer? The app simulates one and you ride with the
  keyboard.
- **Offline areas** — download a place once (roads + elevation), then ride it
  with no network at all.

## Download

Grab the installer for your platform from the
[releases page](https://github.com/psylsph/trundle/releases/latest):

| File | Platform |
| --- | --- |
| `Windows-MSI-...msi` | **Windows** 10/11, x86_64 — the main build |
| `Windows-Store-MSIX-...msix` | Microsoft Store submission — unsigned, not for direct installation |
| `Linux-Debian-x86_64-...deb` | **Linux** — Debian/Ubuntu (x86_64) |
| `Linux-RPM-x86_64-...rpm` | **Linux** — Fedora/RHEL/openSUSE (x86_64) |
| `Linux-AppImage-x86_64-...AppImage` | **Linux** — any distro (x86_64), portable, no install |

> **Windows:** the installers are not code-signed, so SmartScreen may warn
> about an unknown publisher — *More info → Run anyway*.

You need Bluetooth LE and a KICKR CORE (or another FTMS trainer) to ride for
real; **test mode** works with nothing but a keyboard.

## Building from source

Requires Rust stable (2024 edition) and Node LTS.

```sh
cargo test --workspace        # the ride logic, no trainer or network needed
cd ui && npm ci && npm run build
cargo tauri build             # or: ./scripts/install-desktop.sh on Linux, scripts\install-desktop.ps1 on Windows
```

## Data and privacy

- App data (saved areas, DTM tiles, ride logs) lives in the per-user app data
  directory; the `TRUNDLE_DATA` env var overrides it.
- Map data comes from OpenStreetMap (one 1.7 GB file of England from
  Geofabrik, downloaded once) and Environment Agency
  LIDAR, with Ordnance Survey's OpenMap Local for buildings OpenStreetMap
  lacks, cached locally; rides then work fully offline.
- The map of saved routes: coast and main roads from Natural Earth (public
  domain), place names from GeoNames (CC BY 4.0).
- Tarmac pictures: Asphalt 02 from Poly Haven (CC0).
- Map data © OpenStreetMap contributors. © Environment Agency copyright and/or
  database right 2022. Contains OS data © Crown copyright and database right 2026.

## More

- [PLAN.md](PLAN.md) — product shape, physics spec, road-graph rules.
- [ROADMAP.md](ROADMAP.md) — priority order, live status, validation record.
- [AGENTS.md](AGENTS.md) — contributor orientation.

## Licence

Copyright (C) 2026 psylsph. Trundle is free software under the
[GNU General Public License, version 3](LICENSE): use, change and share it, and
pass on the source, under the same licence, with any version you distribute. It
comes with no warranty. Map data, fonts and pictures keep their own licences.
