// Climbs and sprints: the rider's own best times on them, and how a try went.
import { formatDuration } from "./format";
import type { Stretch, StretchView } from "./types";

/** What each is drawn in, on the maps and the road. */
export const STRETCH = { climb: "#d9480f", sprint: "#0b72c4" };

/** "490 m at 3.7%" for a climb; a sprint is flat. */
export function describeStretch(s: {
  kind: string;
  length_m: number;
  gain_m: number;
}): string {
  const long =
    s.length_m < 1000
      ? `${Math.round(s.length_m)} m`
      : `${(s.length_m / 1000).toFixed(1)} km`;
  return s.kind === "climb"
    ? `${long} at ${((s.gain_m / s.length_m) * 100).toFixed(1)}%`
    : long;
}

/** Too little to call. */
const LEVEL_S = 0.5;

/** How far ahead of their best the rider is, or came out. */
export function describeLead(view: StretchView): string {
  const s = Math.abs(view.lead_s);
  if (view.phase === "done") {
    if (view.lead_s > 0) return `New Best, by ${s.toFixed(1)} s`;
    return s < 0.05
      ? "Level with Your Best"
      : `${s.toFixed(1)} s off Your Best`;
  }
  if (s < LEVEL_S) return "Level with Your Best";
  return `${s < 60 ? `${Math.round(s)} s` : formatDuration(s)} ${view.lead_s > 0 ? "Ahead" : "Behind"}`;
}

export const bestOf = (s: Stretch) =>
  s.efforts.reduce((a, b) => (b.time_s < a.time_s ? b : a));

export interface Result {
  stretch: Stretch;
  time_s: number;
  note: string;
}

/** What ride `file` did on each, against every ride before it. */
export function resultsOf(all: Stretch[], file: string): Result[] {
  return all.flatMap((stretch) => {
    const first = stretch.efforts.findIndex((e) => e.file === file);
    if (first < 0) return [];
    const times = stretch.efforts
      .filter((e) => e.file === file)
      .map((e) => e.time_s);
    const time_s = Math.min(...times);
    const before = stretch.efforts.slice(0, first).map((e) => e.time_s);
    const by = Math.min(...before) - time_s;
    const note = !before.length
      ? "First Time"
      : by > 0
        ? `New Best, by ${by.toFixed(1)} s`
        : `${(-by).toFixed(1)} s off Your Best`;
    return [{ stretch, time_s, note }];
  });
}
