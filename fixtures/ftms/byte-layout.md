# FTMS byte layout — research notes

Written 29 December 2026 as Spike A prep (implementation-plan §3). Everything
below comes from the Bluetooth SIG **Fitness Machine Service** specification
(v1.0 text retrieved from the SIG draft archive; v1.0.1 cross-checked against
two independent byte-level write-ups: opulion.dev/guides/ftms-control-point
and warsha.dev BLE protocols reference). Section/table numbers refer to the
SIG spec.

**Revised** after reading the spec text directly (Table 4.10) and the SIG's
own GSS definition for 0x2AD2: only flags bit 0 is inverted (not bits 0 and
2); Total Distance is UINT24; Resistance Level is UINT8, unit 1. See §4.

**Status: the build plan's example packet is correct** (see §3). Open questions
that need the real KICKR CORE are collected in §7.

## 1. UUIDs

| Item | UUID | Use |
|---|---|---|
| Fitness Machine Service | `0x1826` | discovery |
| Indoor Bike Data | `0x2AD2` | notify: power, cadence, speed |
| Fitness Machine Control Point | `0x2AD9` | write commands; answers by **indication** |
| Fitness Machine Status | `0x2ADA` | notify: state changes, control loss |
| Supported Inclination Range | `0x2AD5` | real gradient limits, if exposed |

## 2. Control Point framing

A write is one op code byte plus 0–18 parameter bytes, little endian
throughout (§1.7, Table 4.14). The machine answers twice: a **write response**
("received") then an **indication** ("done", or why not). Only one command may
be outstanding: a second write before the indication gets ATT error
**0xFE "Procedure Already In Progress"** and is discarded, not queued
(§4.16.3, Appendix 2). Writing without indications enabled on the CCCD gets
ATT error **0xFD**. The control point needs an **encrypted link**
(unencrypted writes fail with 0x0F/0x05).

The indication is (`Table 4.23`):

```text
80  <request op code>  <result code>  [response parameter, if any]
```

Result codes (`Table 4.24`) are **1-based**; 0x00 is reserved:

| Result | Meaning | UI behaviour (build plan §4) |
|---|---|---|
| 0x01 | Success | — |
| 0x02 | Op Code Not Supported | log |
| 0x03 | Invalid Parameter | log, check our encoding |
| 0x04 | Operation Failed | e.g. Start when already started |
| 0x05 | Control Not Permitted | "Close Zwift or the Wahoo app" |

Control permission ends on: link drop, Machine Status `0xFF` **Control
Permission Lost** sent to the loser, or the client writing Reset (`0x01`).
After Reset, control must be requested again (§4.16.2.1).

## 3. Set Indoor Bike Simulation Parameters — opcode `0x11`

`Table 4.20`, all little endian:

| Field | Type | Size | Resolution | Unit |
|---|---|---|---|---|
| Wind Speed | SINT16 | 2 | 0.001 | m/s |
| Grade | SINT16 | 2 | 0.01 | % |
| Crr (rolling resistance) | UINT8 | 1 | 0.0001 | — |
| Cw (wind resistance) | UINT8 | 1 | 0.01 | kg/m |

Note there is **no rider mass field** — the trainer's own road-load model
decides the resistance for a given grade.

**Build plan example verified.** `11 00 00 5E 01 32 27` decodes as:

```text
11        Set Indoor Bike Simulation Parameters
00 00     wind   = 0      → 0.000 m/s   (no wind)
5E 01     grade  = 350    → 3.50 %      (0x015E, low byte first)
32        Crr    = 50     → 0.0050
27        Cw     = 39     → 0.39 kg/m
```

which matches the build plan's "3.5% climb, no wind, Crr 0.005, drag 0.39"
exactly. Spec and example agree; no correction needed.

Encoding rules for `ride-trainer::ftms`:

- grade: `round(pct * 100)` as sint16, clamp to ±32767;
- wind: `round(mps * 1000)` as sint16;
- Crr: `round(crr * 10000)` as uint8 (max 0.0255);
- Cw: `round(cw * 100)` as uint8 (max 2.55).

## 4. Indoor Bike Data — `0x2AD2` notifications

Flags first (uint16 LE), then optional fields **in this order** (`Table 4.10`,
§4.9.1). **Only bit 0 ("More Data") is inverted** — 0 means the Instantaneous
Speed field is present (1 means the record is split and speed is absent).
Bits 1–12 are all normal: **1 = field present**:

| Bit | Field | Presence rule | Format |
|---|---|---|---|
| 0 | More Data / Instantaneous Speed | **inverted**: 0 = speed present (record complete); 1 = record split, speed absent | UINT16, 0.01 km/h |
| 1 | Average Speed | 1 = present | UINT16, 0.01 km/h |
| 2 | Instantaneous Cadence | 1 = present | UINT16, 0.5 rpm |
| 3 | Average Cadence | 1 = present | UINT16, 0.5 rpm |
| 4 | Total Distance | 1 = present | UINT24 (3 bytes), 1 m (SIG GSS; spec body leaves the width implicit) |
| 5 | Resistance Level | 1 = present | UINT8, unit 1 (SIG GSS) |
| 6 | Instantaneous Power | 1 = present | SINT16, 1 W |
| 7 | Average Power | 1 = present | SINT16, 1 W |
| 8 | Expended Energy — gates **all three** fields below | 1 = present | UINT16 + UINT16 + UINT8 (5 bytes total); 0xFFFF / 0xFFFF / 0xFF = "not available" (§4.9.1.10–12) |
| 9 | Heart Rate | 1 = present | UINT8, bpm |
| 10 | Metabolic Equivalent | 1 = present | UINT8, 0.1 MET (SIG GSS) |
| 11 | Elapsed Time | 1 = present | UINT16, s (SIG GSS) |
| 12 | Remaining Time | 1 = present | UINT16, s (SIG GSS) |

The spec text does not restate every field's type/size — those live in the SIG
GSS definition for 0x2AD2 (`org.bluetooth.characteristic.indoor_bike_data`);
formats marked *(SIG GSS)* above come from there and should still be checked
against the real trainer (spike A). Fields we actually consume: speed,
cadence, power (plus distance if present).

**Why bit 2 got misread as inverted (earlier revision of this file).** Table
4.10's last column maps each Bike Data bit to a *Fitness Machine Feature*
characteristic bit, and the numbering is offset by one: Bike Data bit 1
("Average Speed present") corresponds to Feature bit 0 ("Average Speed
Supported"), bit 2 → Feature bit 1, and so on. Secondary write-ups that
transposed the two columns concluded bit 2 was inverted like bit 0. It is
not: Table 4.10's "When Set to 0 / When Set to 1" columns are unambiguous for
bits 1–12 (0 = not present, 1 = present). Our codec follows Table 4.10; spike
A still records the KICKR's actual flags bytes as a conformance check.

There is **no inclination field** in Indoor Bike Data — gradient only travels
in the direction we write it (0x11), which is why the feel pipeline (§6.2 of
the implementation plan) must track what it last sent.

## 5. Machine Status — `0x2ADA` notifications

One op code byte plus an optional parameter (`Table 4.26`). Ones that matter:

| Op | Meaning | Parameter |
|---|---|---|
| 0x02 | Stopped/Paused by user | control info (0x01 stop, 0x02 pause) |
| 0x04 | Started/Resumed by user | — |
| 0x08 | Target Power Changed | SINT16, W |
| 0x12 | Simulation Parameters Changed | the 6-byte 0x11 array |
| **0xFF** | **Control Permission Lost** | — |

0xFF is the signal for the §5 fault-button behaviour "disconnect": banner,
backoff retry, re-request control, resend gradient.

## 6. Op codes we use (Table 4.15)

| Op | Procedure | Parameter |
|---|---|---|
| 0x00 | Request Control | none |
| 0x01 | Reset | none (also drops our control!) |
| 0x04 | Set Target Resistance Level | (unused; simulation mode replaces it) |
| 0x05 | Set Target Power | SINT16, W (ERG; the range is in `0x2AD8`, two SINT16 and a UINT16 step) |
| 0x07 | Start or Resume | none |
| 0x08 | Stop or Pause | UINT8: 0x01 stop, 0x02 pause (Table 4.16) |
| 0x11 | Set Indoor Bike Simulation Parameters | §3 above |
| 0x13 | Spin Down Control | (diagnostics only) |
| 0x80 | Response Code | indication framing, §2 |

Connection sequence (build plan §4): subscribe to 0x2AD2/0x2ADA notifications
and 0x2AD9 indications → write 0x00, wait `80 00 01` → write 0x07, wait
`80 07 01` → write 0x11 as gradient changes → on finish, 0x11 with grade 0,
then disconnect.

## 7. Open questions for Spike A (real KICKR CORE)

1. Record the KICKR's actual flags bytes and confirm they follow Table 4.10
   (only bit 0 inverted). The 0x0044 frame in the test vectors is the common
   case to watch.
2. Total Distance width: SIG GSS says UINT24 (3 bytes); some tools read
   UINT32. A flags-0x0010 frame of the wrong width shows up as Truncated or
   TrailingBytes — capture the raw frame.
3. Bit 8 (Expended Energy): the spec gates Total Energy + Energy per hour +
   Energy per Minute (5 bytes) on the single bit. Confirm what the KICKR
   actually puts on the wire — all three, or a subset.
4. Resistance Level: SIG GSS says UINT8, unit 1. Confirm the KICKR sends the
   field at all (simulation mode may omit it) and the value range.
5. Power field signedness (SINT16 expected; confirm).
6. Whether the KICKR indicates `80 11 01` for every 0x11 write, and how
   fast (the 2 Hz gradient send rate assumes sub-500 ms round trips).
7. Elapsed/Remaining Time widths if present (SIG GSS says UINT16).

### Answers from the 2026-12-29 run (28 Bike Data frames)

- **1, confirmed:** every frame had flags `44 00`: speed, cadence and power, with
  only bit 0 inverted.
- **2, 3, 4, 7, not sent:** no Total Distance, Expended Energy, Resistance Level or
  time fields appeared, so their widths remain unverified on this trainer.
- **5, still open:** readings were 58–443 W; no negative value was seen, so the
  sign is unproven.
- **6, confirmed:** all eight 0x11 writes were answered with Success, in 66–121 ms during
  the sweep.
- No Machine Status notifications arrived during the sweep.

Findings go into `fixtures/ftms/test-vectors.toml` as new vectors and the
codec updates to match — spec and real trainer win, per implementation-plan §3.