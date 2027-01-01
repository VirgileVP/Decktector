import { describe, expect, it } from 'vitest'

import type { Ma2OutputStatus, Ma2State, SpeedMasterRoute } from '../model'
import {
  createRoute,
  DEFAULT_MA2_OUTPUT,
  describeMa2Resend,
  describeMa2Status,
  parseMa2Password,
  sanitizeMa2Output,
  SPEED_MASTERS,
  speedMastersOfOthers
} from './ma2-output-config'

function route(id: string, speedMaster: number): SpeedMasterRoute {
  return { id, source: { type: 'master' }, speedMaster }
}

describe('sanitizeMa2Output', () => {
  it('ships off, with the master on Speed Master 3.1 of this machine', () => {
    expect(DEFAULT_MA2_OUTPUT).toEqual({
      enabled: false,
      host: '127.0.0.1',
      port: 30000,
      user: '',
      routes: [{ id: expect.any(String), source: { type: 'master' }, speedMaster: 1 }]
    })
  })

  it('keeps a valid config', () => {
    const config = {
      enabled: true,
      host: '10.0.0.5',
      port: 30001,
      user: 'vj',
      routes: [route('a', 16), { ...route('b', 2), source: { type: 'deck', deckId: 6 } }]
    }
    expect(sanitizeMa2Output(config)).toEqual(config)
  })

  it('falls back to the defaults for anything invalid', () => {
    const wrongFields = { enabled: 1, host: 2, port: '30000', user: null, routes: {} }
    for (const raw of [undefined, null, 'on', [], wrongFields]) {
      expect(sanitizeMa2Output(raw)).toEqual(DEFAULT_MA2_OUTPUT)
    }
  })

  it('rejects ports the backend cannot even read', () => {
    for (const port of [0, -1, 65536, 30000.5, NaN]) {
      expect(sanitizeMa2Output({ ...DEFAULT_MA2_OUTPUT, port }).port).toBe(30000)
    }
  })

  it('drops unusable routes and repeated ids', () => {
    const routes = [
      route('a', 1),
      route('a', 2),
      route('b', 0),
      route('c', 17),
      { ...route('d', 3), source: { type: 'deck', deckId: 7 } },
      'nope'
    ]
    expect(sanitizeMa2Output({ ...DEFAULT_MA2_OUTPUT, routes }).routes).toEqual([route('a', 1)])
  })

  it('goes back to the default route when none of the stored ones is usable', () => {
    expect(sanitizeMa2Output({ ...DEFAULT_MA2_OUTPUT, routes: ['nope'] }).routes).toEqual(
      DEFAULT_MA2_OUTPUT.routes
    )
  })

  it('keeps a list the user emptied', () => {
    expect(sanitizeMa2Output({ ...DEFAULT_MA2_OUTPUT, routes: [] }).routes).toEqual([])
  })
})

describe('parseMa2Password', () => {
  it('keeps a string as it is, and anything else becomes empty', () => {
    expect(parseMa2Password(' pass word ')).toBe(' pass word ')
    for (const raw of [undefined, null, 7, {}, ['x']]) expect(parseMa2Password(raw)).toBe('')
  })
})

describe('Speed Master routes', () => {
  it('offers 3.1 to 3.16', () => {
    expect(SPEED_MASTERS).toEqual([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16])
  })

  it('adds a route on the first free Speed Master', () => {
    expect(createRoute('new', [])).toEqual(route('new', 1))
    expect(createRoute('new', [route('a', 1), route('b', 3)])).toEqual(route('new', 2))
  })

  it('has nothing to add once all are used', () => {
    expect(
      createRoute(
        'new',
        SPEED_MASTERS.map((speedMaster) => route(`r${speedMaster}`, speedMaster))
      )
    ).toBeNull()
  })

  it('lists the Speed Masters other routes use', () => {
    const routes = [route('a', 1), route('b', 3)]
    expect(speedMastersOfOthers(routes, 'a')).toEqual(new Set([3]))
  })
})

describe('describeMa2Status', () => {
  const enabled = { ...DEFAULT_MA2_OUTPUT, enabled: true }

  function status(state: Ma2State, message: string | null = null): Ma2OutputStatus {
    return { state, message, routes: [], resend: { type: 'notConnected' } }
  }

  it('says Off while disabled, whatever the backend reports', () => {
    expect(describeMa2Status(status('connected'), DEFAULT_MA2_OUTPUT, null)).toBe('Off')
  })

  it('has a distinct line for each state', () => {
    const states: Record<Ma2State, string> = {
      off: 'Off',
      invalid: 'Not sending — the user name is missing',
      connecting: 'Connecting to the console…',
      connected: 'Connected',
      loginUnconfirmed:
        'Sending BPM — the console did not confirm the login, so check that the Speed Masters follow',
      loginRefused:
        'Login refused — check the user and the password. Tries again every 30 seconds; switch the output off and on to try now.',
      disconnected: 'Disconnected — the console stopped responding. Reconnects by itself.'
    }
    const messages: Partial<Record<Ma2State, string>> = {
      invalid: 'the user name is missing',
      loginUnconfirmed: 'the console did not confirm the login: check that …',
      loginRefused: 'the console refused the login: check …',
      disconnected: 'the console stopped responding'
    }
    for (const [state, line] of Object.entries(states) as [Ma2State, string][]) {
      expect(describeMa2Status(status(state, messages[state] ?? null), enabled, null)).toBe(line)
    }
    expect(new Set(Object.values(states)).size).toBe(7)
  })

  it('points at the password when it is what stopped the output', () => {
    expect(describeMa2Status(status('off'), enabled, 'double quotes are not allowed')).toBe(
      'Not sending — the password cannot be used'
    )
  })
})

describe('describeMa2Resend', () => {
  it('announces the BPM, or says what is in the way', () => {
    expect(describeMa2Resend({ type: 'ready', bpm: 124 })).toContain('124 BPM')
    expect(describeMa2Resend({ type: 'decksInUse' })).toBe(
      'Available when no deck is playing or on air'
    )
    expect(describeMa2Resend({ type: 'notConnected' })).toContain('connected')
    expect(describeMa2Resend({ type: 'noBpmYet' })).toContain('not played')
    expect(describeMa2Resend({ type: 'noMasterRoute' })).toContain('No Speed Master')
  })
})
