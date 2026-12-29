// Smoothing for the watts on screen only: the ride, the trainer and the saved
// log all use the raw figure.

/** Choices in seconds; 0 shows each reading as it comes. */
export const POWER_WINDOWS = [0, 1, 3, 5, 10, 30]
export const DEFAULT_POWER_WINDOW = 3

export function savedPowerWindow(saved: string | null): number {
  const n = Number(saved ?? DEFAULT_POWER_WINDOW)
  return POWER_WINDOWS.includes(n) ? n : DEFAULT_POWER_WINDOW
}

/** Returns a function giving the mean of the readings in the last `seconds`. */
export function rollingAverage(seconds: number) {
  const samples: [number, number][] = []
  return (nowS: number, watts: number): number => {
    samples.push([nowS, watts])
    while (samples[0][0] < nowS - seconds) samples.shift()
    return samples.reduce((sum, [, w]) => sum + w, 0) / samples.length
  }
}
