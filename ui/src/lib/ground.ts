/** Fetches the map's ground tiles, whose colours are heights. */
import { addProtocol } from 'maplibre-gl'

const SCHEME = 'ground'

/** Where MapLibre is told the tiles in the folder at `url` are. */
export function groundTiles(url: string): string {
  return `${SCHEME}://${url}/{z}/{x}/{y}.png`
}

/**
 * Left to itself MapLibre reads them in a worker, all through one canvas, and
 * WebKitGTK now and then gives a tile the picture of another: a cliff beside the
 * road, until the next ride. An image element is read on a canvas of its own.
 */
export async function groundPicture(url: string, signal: AbortSignal): Promise<HTMLImageElement> {
  const reply = await fetch(url.slice(`${SCHEME}://`.length), { signal })
  if (!reply.ok) throw new Error(`no ground tile: ${reply.status}`)
  const file = URL.createObjectURL(await reply.blob())
  try {
    const picture = new Image()
    picture.src = file
    await picture.decode()
    return picture
  } finally {
    URL.revokeObjectURL(file)
  }
}

export function serveGround() {
  addProtocol(SCHEME, async ({ url }, { signal }) => ({ data: await groundPicture(url, signal) }))
}
