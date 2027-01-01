import { invoke, isTauri } from '@tauri-apps/api/core'
import { create, type StoreApi } from 'zustand'

import { parseCustomLogo, type CustomLogo } from '../lib/custom-logo'
import { useSettings, type Settings } from './settings'

/**
 * The header logo a remote browser was sent, kept apart from its own settings
 * so that neither resetting them nor a named screen can change it.
 * `undefined` until the app has sent one, so the NEON logo never flashes first.
 */
const useRemoteLogo = create<{ logo: CustomLogo | undefined }>(() => ({ logo: undefined }))

/** Hands the logo to `publish`, now and on every change. Returns the teardown function. */
export function publishLogo(
  store: Pick<StoreApi<Pick<Settings, 'customLogo'>>, 'getState' | 'subscribe'>,
  publish: (logo: CustomLogo) => void
): () => void {
  publish(store.getState().customLogo)
  return store.subscribe(({ customLogo }, previous) => {
    if (customLogo !== previous.customLogo) publish(customLogo)
  })
}

/** Keeps the remote browsers' logo the same as this app's. Main window only; a no-op outside Tauri. */
export function connectLogoToRemote(): () => void {
  if (!isTauri()) return () => {}
  return publishLogo(useSettings, (logo) => {
    invoke('set_remote_logo', { logo }).catch((error) =>
      console.error('Failed to send the logo to the remote view:', error)
    )
  })
}

/** In a remote browser: shows the logo the app sent. */
export function applyRemoteLogo(payload: unknown): void {
  useRemoteLogo.setState({ logo: parseCustomLogo(payload) })
}

/** The logo to show in the header: this app's own, or in a remote browser the app's. */
export function useHeaderLogo(): CustomLogo | undefined {
  const own = useSettings((s) => s.customLogo)
  const sent = useRemoteLogo((s) => s.logo)
  return isTauri() ? own : sent
}

/** Read outside React. */
export const remoteLogo = (): CustomLogo | undefined => useRemoteLogo.getState().logo
