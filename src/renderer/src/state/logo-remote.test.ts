import { describe, expect, it } from 'vitest'
import { createStore } from 'zustand/vanilla'

import type { CustomLogo } from '../lib/custom-logo'
import { applyRemoteLogo, publishLogo, remoteLogo } from './logo-remote'
import { useSettings } from './settings'

const LOGO = 'data:image/png;base64,AAAA'

describe('publishLogo', () => {
  it('sends the logo at once, then only when it changes, until torn down', () => {
    const store = createStore<{ customLogo: CustomLogo; uiScale: number }>(() => ({
      customLogo: null,
      uiScale: 1
    }))
    const sent: CustomLogo[] = []
    const stop = publishLogo(store, (logo) => sent.push(logo))
    expect(sent).toEqual([null])

    store.setState({ uiScale: 1.2 })
    store.setState({ customLogo: LOGO })
    expect(sent).toEqual([null, LOGO])

    stop()
    store.setState({ customLogo: null })
    expect(sent).toHaveLength(2)
  })
})

describe('applyRemoteLogo', () => {
  it('shows what the app sent, whatever this browser does with its settings', () => {
    expect(remoteLogo()).toBeUndefined()

    applyRemoteLogo(LOGO)
    useSettings.getState().resetAll()
    expect(remoteLogo()).toBe(LOGO)

    applyRemoteLogo(null)
    expect(remoteLogo()).toBeNull()
  })

  it('falls back to the built-in logo on anything that is not an image', () => {
    applyRemoteLogo('javascript:alert(1)')
    expect(remoteLogo()).toBeNull()
  })
})
