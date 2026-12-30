// The rider's choices: kept by the web view, which reads at once, and beside
// their rides and maps, so that every copy of Trundle on the computer agrees.
import { invoke } from '@tauri-apps/api/core'

/** Before anything reads a choice: bring back what was last kept. */
export async function restoreChoices() {
  try {
    const kept = JSON.parse((await invoke<string | null>('kept_choices')) ?? '{}')
    for (const [key, value] of Object.entries(kept)) localStorage.setItem(key, String(value))
  } catch {
    // The web view's own copy will do.
  }
}

/** Remember a choice; null forgets it. */
export function keep(key: string, value: string | null) {
  if (value === null) localStorage.removeItem(key)
  else localStorage.setItem(key, value)
  const send = async () => invoke('keep_choices', { json: JSON.stringify({ ...localStorage }) })
  send().catch(() => {})
}
