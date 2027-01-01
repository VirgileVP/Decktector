import { invoke, isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { create } from 'zustand'

import type { Ma2OutputStatus } from '../model'

interface Ma2OutputState {
  status: Ma2OutputStatus
  /** Why the backend rejected the current password; `null` when it did not. */
  passwordError: string | null
}

export const useMa2OutputStore = create<Ma2OutputState>(() => ({
  status: { state: 'off', message: null, routes: [], resend: { type: 'notConnected' } },
  passwordError: null
}))

function setStatus(status: Ma2OutputStatus): void {
  useMa2OutputStore.setState({ status })
}

export function setMa2PasswordError(passwordError: string | null): void {
  useMa2OutputStore.setState({ passwordError })
}

/**
 * Wires the store to the grandMA2 output's status ticks and hydrates it.
 * Returns the teardown function. Same shape as `connectTempoOutputStatus`.
 */
export function connectMa2OutputStatus(): () => void {
  if (!isTauri()) return () => {}

  const pending = listen<Ma2OutputStatus>('tempo:ma2-status', ({ payload }) => setStatus(payload))

  pending
    .then(() => invoke<Ma2OutputStatus>('ma2_output_status'))
    .then(setStatus)
    .catch((error) => console.error('Failed to hydrate the grandMA2 output status:', error))

  return () => {
    pending.then((unlisten) => unlisten(), ignoreAttachFailure)
  }
}

/**
 * Sends the master's last BPM to the console again. Resolves to the BPM sent,
 * or `null` if none was.
 */
export async function resendMa2MasterBpm(): Promise<number | null> {
  try {
    return await invoke<number | null>('resend_ma2_master_bpm')
  } catch (error) {
    console.error('Failed to send the last BPM to the grandMA2:', error)
    return null
  }
}

function ignoreAttachFailure(): void {}
