import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import {
  createScreenSaver,
  parseScreenDisplay,
  pickScreenSettings,
  type SaveResult
} from './remote-screen'
import { DEFAULT_SETTINGS } from './settings'

describe('pickScreenSettings', () => {
  it('leaves out the outputs, the network and the password', () => {
    const picked = pickScreenSettings({ ...DEFAULT_SETTINGS, ma2Password: 'secret' })

    expect(JSON.stringify(picked)).not.toContain('secret')
    expect(
      Object.keys(picked).filter((key) => /^(ma2|link|tempo|timecode|remote)/.test(key))
    ).toEqual([])
    expect(picked.showDeckBpm).toBe(true)
  })
})

describe('parseScreenDisplay', () => {
  it('reads back what was saved', () => {
    const settings = { ...DEFAULT_SETTINGS, uiScale: 1.2, showDeckBpm: false }
    const saved = JSON.parse(
      JSON.stringify({ settings: pickScreenSettings(settings), deckView: 'quad' })
    )

    expect(parseScreenDisplay(saved, DEFAULT_SETTINGS)).toEqual({
      settings: pickScreenSettings(settings),
      deckView: 'quad'
    })
  })

  it('keeps the current value where the saved one is missing or of the wrong kind', () => {
    const current = { ...DEFAULT_SETTINGS, uiScale: 1.1, dimIdleDecks: false }
    const display = parseScreenDisplay(
      { settings: { uiScale: 'big', showDeckBpm: 3 }, deckView: 'sideways' },
      current
    )

    expect(display?.settings).toEqual(pickScreenSettings(current))
    expect(display?.deckView).toBe('stack')
  })

  it('ignores settings a screen has no say in', () => {
    const display = parseScreenDisplay(
      { settings: { remotePort: 1, ma2Password: 'x', customLogo: null } },
      DEFAULT_SETTINGS
    )

    expect(display?.settings).not.toHaveProperty('remotePort')
    expect(display?.settings).not.toHaveProperty('ma2Password')
    expect(display?.settings).not.toHaveProperty('customLogo')
  })

  it('has nothing to apply for a screen that never saved', () => {
    expect(parseScreenDisplay(null, DEFAULT_SETTINGS)).toBeNull()
  })
})

describe('createScreenSaver', () => {
  beforeEach(() => vi.useFakeTimers())
  afterEach(() => vi.useRealTimers())

  const setUp = (
    results: SaveResult[] = []
  ): { edit: (value: string) => void; flush: () => void; sent: string[] } => {
    let current = 'a'
    const sent: string[] = []
    const saver = createScreenSaver(
      () => current,
      async (body) => {
        sent.push(body)
        return results.shift() ?? 'saved'
      },
      'a'
    )
    return {
      edit: (value) => {
        current = value
        saver.schedule()
      },
      flush: saver.flush,
      sent
    }
  }

  it('sends one save for a burst of changes', async () => {
    const { edit, sent } = setUp()
    edit('b')
    edit('c')
    await vi.runAllTimersAsync()
    expect(sent).toEqual(['c'])
  })

  it('sends nothing when nothing really changed', async () => {
    const { edit, sent } = setUp()
    edit('a')
    await vi.runAllTimersAsync()
    expect(sent).toEqual([])
  })

  it('tries again until the app has it', async () => {
    const { edit, sent } = setUp(['failed', 'failed'])
    edit('b')
    await vi.runAllTimersAsync()
    expect(sent).toEqual(['b', 'b', 'b'])
  })

  it('stops once the screen is gone', async () => {
    const { edit, sent } = setUp(['refused'])
    edit('b')
    await vi.runAllTimersAsync()
    edit('c')
    await vi.runAllTimersAsync()
    expect(sent).toEqual(['b'])
  })

  it('saves at once what is waiting when the page closes', () => {
    const { edit, flush, sent } = setUp()
    edit('b')
    flush()
    expect(sent).toEqual(['b'])
  })
})
