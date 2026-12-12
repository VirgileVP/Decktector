import { describe, expect, it, vi } from 'vitest'

import type { DeckTrack, EngineSnapshot } from '../../model'
import { createTauriTransport, RESYNC_CHANNEL, type TauriBridge } from './tauri'
import type { EngineHandlers } from './types'

type Listener = (event: { payload: unknown }) => void

/** An in-memory stand-in for the app shell: records listeners, serves snapshots in order. */
function fakeBridge(snapshots: EngineSnapshot[]): TauriBridge & {
  fire(channel: string, payload?: unknown): void
} {
  const listeners = new Map<string, Listener>()
  let served = 0
  return {
    listen(channel, handler) {
      listeners.set(channel, handler as Listener)
      return Promise.resolve(() => listeners.delete(channel))
    },
    fetchSnapshot() {
      return Promise.resolve(snapshots[Math.min(served++, snapshots.length - 1)])
    },
    fire(channel, payload = null) {
      listeners.get(channel)?.({ payload })
    }
  }
}

function recordingHandlers(): EngineHandlers & { snapshots: EngineSnapshot[] } {
  const snapshots: EngineSnapshot[] = []
  return {
    snapshots,
    snapshot: (snapshot) => snapshots.push(snapshot),
    networkState: vi.fn(),
    deviceConnected: vi.fn(),
    deviceDisconnected: vi.fn(),
    deckState: vi.fn(),
    deckTrack: vi.fn()
  }
}

function snapshotWithTrack(title: string): EngineSnapshot {
  const deckTrack = { deckId: 1, track: { title } } as unknown as DeckTrack
  return { networkState: 'connected', devices: [], decks: [], tracks: [deckTrack] }
}

function emptySnapshot(): EngineSnapshot {
  return { networkState: 'connected', devices: [], decks: [], tracks: [] }
}

/** A stand-in shell whose snapshots resolve only when the test says so, by request order. */
function deferredBridge(): TauriBridge & {
  fire(channel: string, payload?: unknown): void
  resolveSnapshot(request: number, snapshot: EngineSnapshot): void
  rejectSnapshot(request: number): void
} {
  const listeners = new Map<string, Listener>()
  const requests: { resolve(snapshot: EngineSnapshot): void; reject(error: Error): void }[] = []
  return {
    listen(channel, handler) {
      listeners.set(channel, handler as Listener)
      return Promise.resolve(() => listeners.delete(channel))
    },
    fetchSnapshot() {
      return new Promise((resolve, reject) => requests.push({ resolve, reject }))
    },
    fire(channel, payload = null) {
      listeners.get(channel)?.({ payload })
    },
    resolveSnapshot(request, snapshot) {
      requests[request].resolve(snapshot)
    },
    rejectSnapshot(request) {
      requests[request].reject(new Error('snapshot failed'))
    }
  }
}

/** Handlers that log what reaches the store, in order. */
function recordingStore(): { handlers: EngineHandlers; log: string[] } {
  const log: string[] = []
  return {
    log,
    handlers: {
      snapshot: () => log.push('snapshot'),
      networkState: vi.fn(),
      deviceConnected: vi.fn(),
      deviceDisconnected: vi.fn(),
      deckState: vi.fn(),
      deckTrack: ({ deckId, track }) => log.push(`track ${deckId} ${track?.title}`)
    }
  }
}

/** Lets every already-settled promise callback run. */
const flush = (): Promise<void> => new Promise((resolve) => setTimeout(resolve, 0))

describe('createTauriTransport', () => {
  it('hydrates from the snapshot once listeners are attached', async () => {
    const before = snapshotWithTrack('Before')
    const handlers = recordingHandlers()

    createTauriTransport(fakeBridge([before])).connect(handlers)
    await flush()

    expect(handlers.snapshots).toEqual([before])
  })

  it('re-hydrates from a fresh snapshot when the shell reports dropped events', async () => {
    const before = snapshotWithTrack('Before')
    const after = snapshotWithTrack('After')
    const bridge = fakeBridge([before, after])
    const handlers = recordingHandlers()

    createTauriTransport(bridge).connect(handlers)
    await flush()
    bridge.fire(RESYNC_CHANNEL)
    await flush()

    expect(handlers.snapshots).toEqual([before, after])
  })

  it('keeps a track that loads while the snapshot is on its way', async () => {
    const bridge = deferredBridge()
    const store = recordingStore()

    createTauriTransport(bridge).connect(store.handlers)
    await flush()
    // The engine took the snapshot before deck 4 loaded; the load's event
    // overtakes the snapshot on its way to the window.
    bridge.fire('engine:deck:track', { deckId: 4, track: { title: 'Fresh' } })
    bridge.resolveSnapshot(0, emptySnapshot())
    await flush()

    expect(store.log).toEqual(['snapshot', 'track 4 Fresh'])
  })

  it('delivers events straight away when no snapshot is on its way', async () => {
    const bridge = deferredBridge()
    const store = recordingStore()

    createTauriTransport(bridge).connect(store.handlers)
    await flush()
    bridge.resolveSnapshot(0, emptySnapshot())
    await flush()
    bridge.fire('engine:deck:track', { deckId: 2, track: { title: 'Live' } })

    expect(store.log).toEqual(['snapshot', 'track 2 Live'])
  })

  it('applies only the latest snapshot when resyncs overlap, then replays what it held', async () => {
    const bridge = deferredBridge()
    const store = recordingStore()

    createTauriTransport(bridge).connect(store.handlers)
    await flush()
    bridge.fire('engine:deck:track', { deckId: 1, track: { title: 'A' } })
    bridge.fire(RESYNC_CHANNEL)
    bridge.fire('engine:deck:track', { deckId: 1, track: { title: 'B' } })
    bridge.resolveSnapshot(0, emptySnapshot())
    await flush()
    expect(store.log).toEqual([])

    bridge.resolveSnapshot(1, emptySnapshot())
    await flush()

    expect(store.log).toEqual(['snapshot', 'track 1 A', 'track 1 B'])
  })

  it('lets held events through when the snapshot fails', async () => {
    const bridge = deferredBridge()
    const store = recordingStore()
    vi.spyOn(console, 'error').mockImplementation(() => {})

    createTauriTransport(bridge).connect(store.handlers)
    await flush()
    bridge.fire('engine:deck:track', { deckId: 3, track: { title: 'Kept' } })
    bridge.rejectSnapshot(0)
    await flush()
    bridge.fire('engine:deck:track', { deckId: 3, track: { title: 'Next' } })

    expect(store.log).toEqual(['track 3 Kept', 'track 3 Next'])
  })

  it('stops resyncing once torn down', async () => {
    const bridge = fakeBridge([snapshotWithTrack('Before')])
    const handlers = recordingHandlers()

    const teardown = createTauriTransport(bridge).connect(handlers)
    await flush()
    teardown()
    await flush()
    bridge.fire(RESYNC_CHANNEL)
    await flush()

    expect(handlers.snapshots).toHaveLength(1)
  })
})
