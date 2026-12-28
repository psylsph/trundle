// The single seam to the Tauri shell. Everything the UI calls lives here so
// tests and the browser-dev fallback can stub it in one place.

import { Channel, invoke } from '@tauri-apps/api/core'
import type { Frame, MsgLog, RideCmd, TrainerInfo } from './types'

export async function connect(
  seed: number,
  onFrame: (frame: Frame) => void,
): Promise<TrainerInfo> {
  const channel = new Channel<Frame>()
  channel.onmessage = onFrame
  return invoke('connect', { seed, channel })
}

export async function disconnect(): Promise<void> {
  await invoke('disconnect')
}

export async function rideCommand(cmd: RideCmd): Promise<void> {
  await invoke('ride_command', { cmd })
}

/** The area graph as WGS84 GeoJSON for the map (BNG never leaves the shell). */
export async function graphGeojson(): Promise<unknown> {
  return invoke('graph_geojson')
}

export async function teleportAt(lon: number, lat: number): Promise<void> {
  await invoke('teleport_at', { lon, lat })
}

export async function fetchMessages(): Promise<MsgLog[]> {
  return invoke('messages')
}