import { describe, expect, it } from 'vitest'

import type { LinkOutputStatus } from '../model'
import { DEFAULT_LINK_OUTPUT, describeLinkStatus, sanitizeLinkOutput } from './link-output-config'

describe('sanitizeLinkOutput', () => {
  it('ships off, following the master', () => {
    expect(DEFAULT_LINK_OUTPUT).toEqual({ enabled: false, source: { type: 'master' } })
  })

  it('keeps a valid config', () => {
    const config = { enabled: true, source: { type: 'deck', deckId: 6 } }
    expect(sanitizeLinkOutput(config)).toEqual(config)
  })

  it('falls back to the defaults for anything invalid', () => {
    for (const raw of [undefined, null, 'on', [], { enabled: 'yes', source: 'master' }]) {
      expect(sanitizeLinkOutput(raw)).toEqual(DEFAULT_LINK_OUTPUT)
    }
  })

  it('goes back to the master for a deck that cannot exist', () => {
    for (const deckId of [0, 7, 300, 1.5, '2']) {
      expect(sanitizeLinkOutput({ enabled: true, source: { type: 'deck', deckId } })).toEqual({
        enabled: true,
        source: { type: 'master' }
      })
    }
  })
})

describe('describeLinkStatus', () => {
  const enabled = { ...DEFAULT_LINK_OUTPUT, enabled: true }
  const running: LinkOutputStatus = { running: true, peers: 0, bpm: null }

  it('says Off while disabled, whatever the backend reports', () => {
    expect(describeLinkStatus({ ...running, peers: 2 }, DEFAULT_LINK_OUTPUT)).toBe('Off')
  })

  it('says what to do when the session did not open', () => {
    expect(describeLinkStatus({ ...running, running: false }, enabled)).toBe(
      'Not running — if this lasts, switch the output off and on again'
    )
  })

  it('counts the connected apps', () => {
    expect(describeLinkStatus(running, enabled)).toBe(
      'On — no Link app connected · waiting for a BPM'
    )
    expect(describeLinkStatus({ ...running, peers: 1, bpm: 128.04 }, enabled)).toBe(
      'On — 1 Link app connected · 128.0 BPM'
    )
    expect(describeLinkStatus({ ...running, peers: 3, bpm: 128 }, enabled)).toBe(
      'On — 3 Link apps connected · 128.0 BPM'
    )
  })
})
