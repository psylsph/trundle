# Trundle

![CI](https://github.com/psylsph/trundle/actions/workflows/ci.yml/badge.svg)
[![Release](https://img.shields.io/github/v/release/psylsph/trundle?sort=semver)](https://github.com/psylsph/trundle/releases/latest)
[![Buy Me a Coffee](https://cdn.buymeacoffee.com/buttons/v2/default-blue.png)](https://www.buymeacoffee.com/psylsph)

**[psylsph.github.io/trundle](https://psylsph.github.io/trundle)** — screenshots and downloads.
On Windows, **[get it from the Microsoft Store](https://apps.microsoft.com/detail/9nhptb3ztbjp)**.

**Ride the roads round home on your turbo trainer.**

![Riding a village road in summer, with a friend alongside and green hills ahead](site/img/ride.jpg)

Trundle is a desktop app that connects to a **Wahoo KICKR CORE** over Bluetooth
and makes the trainer's resistance follow the real gradient of the road in
front of you. Set home once, then pedal out and roam the real streets around
you: your known hills arrive at the right moment, at the right effort.

Runs on Windows and Linux, with maps of England. No account, no adverts, no
tracking: your rides stay on your machine. Built with Tauri 2 (Rust + Svelte 5),
Three.js, MapLibre and OpenStreetMap.

| | |
| --- | --- |
| ![Climbing a hedge-lined lane in summer, seen from behind the bike](site/img/third.jpg) | ![Riders on a snowy lane with bare trees](site/img/snow.jpg) |
| ![Riders with their lights on under a low autumn sun](site/img/evening.jpg) | ![Riders on a wet, shining road under a grey sky](site/img/rain.jpg) |
| ![The 3D map, with a panel to choose the way at the next junction](site/img/map3d.jpg) | ![A preview of an 18 km hilly loop](site/img/route.jpg) |

## What it does

- **Real roads, real hills:** OpenStreetMap roads with heights from the
  Environment Agency's 1 m laser survey of England, cleaned and graded.
- **Free rides:** choose a direction at every junction, turn round when you
  like, and *Take Me Home* finds the way back. The map grows as you ride.
- **Made-up routes:** pick a distance, how hilly, loop or one way, on or off
  road, by quiet roads if you like, and any places it should pass.
- **GPX routes:** follow one from anywhere in England, or leave it at any time.
- **Four views:** 1st person, 3rd person, a 3D map and a flat one.
- **Detailed scenery:** hedges, houses, gardens and bridges where the map has
  them, in the season, time of day and weather you choose.
- **Company:** simulated friends to ride with and draft behind.
- **Something to race:** climbs and sprints picked out of your past rides, or
  the ghost of a whole one.
- **Roads ridden:** a map of everywhere you have been, and how much is left.
- **Gradient Feel:** how much of the true hill the trainer gives you. 100 % is
  the real gradient; the default is a gentler 50 %.
- **Hold Power** (beta): the trainer holds a steady power (ERG) instead of the hills.
- **Heart rate:** a Bluetooth strap shows your heart rate and zones.
- **Ride recording:** saved every second, survives a crash, and exports as FIT
  (Strava accepts it), without the first and last 200 m if you wish.
- **Offline:** once a map is downloaded, it needs no network. The first is about
  3.5 GB.
- **Test mode:** no trainer? The app simulates one and you ride with the
  keyboard.

What each version brought is in [CHANGELOG.md](CHANGELOG.md).

## Download

**Windows:** [get Trundle from the Microsoft Store](https://apps.microsoft.com/detail/9nhptb3ztbjp). It installs without
warnings, and the Store keeps it up to date.

**Linux, or Windows without the Store:** grab the installer for your platform from the
[releases page](https://github.com/psylsph/trundle/releases/latest):

| File | Platform |
| --- | --- |
| `Windows-MSI-...msi` | **Windows** 10/11, x86_64 — without the Store |
| `Windows-Store-MSIX-...msix` | The package sent to the Store — unsigned, not for direct installation |
| `Linux-Debian-x86_64-...deb` | **Linux** — Debian/Ubuntu (x86_64) |
| `Linux-RPM-x86_64-...rpm` | **Linux** — Fedora/RHEL/openSUSE (x86_64) |
| `Linux-AppImage-x86_64-...AppImage` | **Linux** — any distro (x86_64), portable, no install |

> **Windows:** the MSI is not code-signed, so SmartScreen may warn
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
