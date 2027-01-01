import { afterEach, describe, expect, it, vi } from 'vitest'
import { createStore } from 'zustand/vanilla'

import type { LineupData } from '../lib/lineup'
import { useLineup } from './lineup'
import { applyRemoteLineup, publishLineup } from './lineup-remote'

function night(artist: string): LineupData {
  return {
    slots: [{ id: 'a', artist, note: 'USB 2', startOffset: 1200 }],
    endOffset: 1500,
    doorsOffset: null
  }
}

describe('publishLineup', () => {
  it('sends the lineup at once, then every change, until torn down', () => {
    const store = createStore<LineupData>(() => night('Before'))
    const sent: LineupData[] = []
    const stop = publishLineup(store, (lineup) => sent.push(lineup))
    expect(sent).toEqual([night('Before')])

    store.setState(night('After'))
    expect(sent).toEqual([night('Before'), night('After')])

    stop()
    store.setState(night('Too late'))
    expect(sent).toHaveLength(2)
  })
})

describe('applyRemoteLineup', () => {
  afterEach(() => vi.restoreAllMocks())

  it("replaces the browser's own lineup, clearing what the app cleared", () => {
    applyRemoteLineup(night('Headliner'))
    expect(useLineup.getState()).toMatchObject(night('Headliner'))

    const cleared = { slots: [], endOffset: null, doorsOffset: null }
    applyRemoteLineup(cleared)
    expect(useLineup.getState()).toMatchObject(cleared)
  })

  it.each([null, 'text', {}, { slots: 'none' }])(
    'keeps the lineup on a malformed %j',
    (payload) => {
      vi.spyOn(console, 'error').mockImplementation(() => {})
      applyRemoteLineup(night('Kept'))
      applyRemoteLineup(payload)
      expect(useLineup.getState()).toMatchObject(night('Kept'))
    }
  )
})
