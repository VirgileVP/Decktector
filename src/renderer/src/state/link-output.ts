import { invoke, isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { create } from 'zustand'

import type { LinkOutputStatus } from '../model'

interface LinkOutputState {
  status: LinkOutputStatus
}

export const useLinkOutputStore = create<LinkOutputState>(() => ({
  status: { running: false, peers: 0, bpm: null }
}))

function setStatus(status: LinkOutputStatus): void {
  useLinkOutputStore.setState({ status })
}

/**
 * Wires the store to the Ableton Link output's status ticks and hydrates it.
 * Returns the teardown function. Same shape as `connectTempoOutputStatus`.
 */
export function connectLinkOutputStatus(): () => void {
  if (!isTauri()) return () => {}

  const pending = listen<LinkOutputStatus>('tempo:link-status', ({ payload }) => setStatus(payload))

  pending
    .then(() => invoke<LinkOutputStatus>('link_output_status'))
    .then(setStatus)
    .catch((error) => console.error('Failed to hydrate the Ableton Link output status:', error))

  return () => {
    pending.then((unlisten) => unlisten(), ignoreAttachFailure)
  }
}

function ignoreAttachFailure(): void {}
