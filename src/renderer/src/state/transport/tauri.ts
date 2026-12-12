import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'

import type { DeckState, DeckTrack, DeviceInfo, EngineSnapshot, NetworkState } from '../../model'
import type { EngineHandlers, EngineTransport } from './types'

/**
 * Channel the app shell emits on when its bridge fell behind the engine and
 * dropped events — mirrors `RESYNC_CHANNEL` in `src-tauri/src/events.rs`.
 */
export const RESYNC_CHANNEL = 'engine:resync'

/** The slice of the Tauri API this transport talks through. */
export interface TauriBridge {
  listen<T>(channel: string, handler: (event: { payload: T }) => void): Promise<UnlistenFn>
  fetchSnapshot(): Promise<EngineSnapshot>
}

/**
 * Feeds the store from the desktop app shell: engine events arrive as Tauri
 * events, and the current snapshot is fetched through the `engine_snapshot`
 * command — once on connect, and again whenever the shell reports it dropped
 * events, since a missed track change would otherwise stick until the next.
 *
 * Listeners are attached before the snapshot is requested, so nothing the
 * engine reports while we are hydrating is lost. The snapshot travels apart
 * from the events, though, so an event can overtake it: a track that loads
 * just after the engine took the snapshot reaches the store first, and the
 * older snapshot would then wipe it — leaving that deck empty until its next
 * load. Events that arrive while a snapshot is on its way are therefore held
 * back and replayed on top of it, in order. Replaying one the snapshot
 * already includes is harmless: every later event is replayed after it.
 */
export function createTauriTransport(bridge: TauriBridge): EngineTransport {
  return {
    connect(handlers: EngineHandlers): () => void {
      /** Events held back while a snapshot is on its way; `null` when none is. */
      let held: (() => void)[] | null = null
      /** Counts snapshot requests, so only the latest one gets applied. */
      let requested = 0

      const deliver = (apply: () => void): void => {
        if (held) held.push(apply)
        else apply()
      }

      const release = (): void => {
        const replay = held ?? []
        held = null
        for (const apply of replay) apply()
      }

      const hydrate = (): Promise<void> => {
        const request = ++requested
        held ??= []
        return bridge.fetchSnapshot().then(
          (snapshot) => {
            // A newer request is on its way and will cover everything held so far.
            if (request !== requested) return
            handlers.snapshot(snapshot)
            release()
          },
          (error) => {
            console.error('Failed to hydrate from the engine snapshot:', error)
            if (request === requested) release()
          }
        )
      }

      const pending = [
        ...subscribe(bridge, handlers, deliver),
        bridge.listen<null>(RESYNC_CHANNEL, () => void hydrate())
      ]

      Promise.all(pending)
        .then(hydrate)
        .catch((error) => console.error('Failed to listen to the engine:', error))

      return () => {
        for (const listener of pending) {
          // A listener still being attached when the store tears down must
          // not outlive it, so unsubscribe as soon as it resolves. Attach
          // failures were already reported by the chain above.
          listener.then((unlisten) => unlisten(), ignoreAttachFailure)
        }
      }
    }
  }
}

export const tauriTransport: EngineTransport = createTauriTransport({
  listen,
  fetchSnapshot: () => invoke<EngineSnapshot>('engine_snapshot')
})

function subscribe(
  bridge: TauriBridge,
  handlers: EngineHandlers,
  deliver: (apply: () => void) => void
): Promise<UnlistenFn>[] {
  return [
    bridge.listen<NetworkState>('engine:network:state', ({ payload }) =>
      deliver(() => handlers.networkState(payload))
    ),
    bridge.listen<DeviceInfo>('engine:device:connected', ({ payload }) =>
      deliver(() => handlers.deviceConnected(payload))
    ),
    bridge.listen<DeviceInfo>('engine:device:disconnected', ({ payload }) =>
      deliver(() => handlers.deviceDisconnected(payload))
    ),
    bridge.listen<DeckState>('engine:deck:state', ({ payload }) =>
      deliver(() => handlers.deckState(payload))
    ),
    bridge.listen<DeckTrack>('engine:deck:track', ({ payload }) =>
      deliver(() => handlers.deckTrack(payload))
    )
  ]
}

function ignoreAttachFailure(): void {}
