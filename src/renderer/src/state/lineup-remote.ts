import { invoke, isTauri } from '@tauri-apps/api/core'
import type { StoreApi } from 'zustand'

import { isRecord } from '../lib/is-record'
import type { LineupData } from '../lib/lineup'
import { useLineup } from './lineup'

/**
 * Hands `store`'s lineup to `publish`, now and on every change. Returns the
 * teardown function.
 */
export function publishLineup(
  store: Pick<StoreApi<LineupData>, 'getState' | 'subscribe'>,
  publish: (lineup: LineupData) => void
): () => void {
  const push = ({ slots, endOffset, doorsOffset }: LineupData): void =>
    publish({ slots, endOffset, doorsOffset })

  push(store.getState())
  return store.subscribe(push)
}

/**
 * Keeps the remote browsers' lineup the same as this app's. Main window only:
 * it already receives the edits other windows make. A no-op outside Tauri —
 * a remote browser shows the lineup it is sent and never sends one.
 */
export function connectLineupToRemote(): () => void {
  if (!isTauri()) return () => {}
  return publishLineup(useLineup, (lineup) => {
    invoke('set_remote_lineup', { lineup }).catch((error) =>
      console.error('Failed to send the lineup to the remote view:', error)
    )
  })
}

/** In a remote browser: shows the lineup the app sent instead of this browser's own. */
export function applyRemoteLineup(payload: unknown): void {
  if (!isRecord(payload) || !Array.isArray(payload.slots)) {
    console.error('Ignoring a malformed remote lineup')
    return
  }
  const { slots, endOffset, doorsOffset } = payload as unknown as LineupData
  useLineup.setState({ slots, endOffset, doorsOffset })
}
