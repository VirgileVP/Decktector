import { describe, expect, it } from 'vitest'

import type { DeckState, DiscoveredDevice, NetworkInterfaceInfo, TrackInfo } from '../model'
import {
  describeVirtualDevice,
  discoverySteps,
  formatElapsed,
  isOnSubnet,
  nextLastSeenAt,
  playerTrackStatus,
  resolveProlinkInterface,
  type ResolvedInterface
} from './device-discovery'

function device(overrides: Partial<DiscoveredDevice>): DiscoveredDevice {
  return {
    name: 'CDJ-3000',
    deviceNumber: 1,
    kind: 'player',
    ip: '169.254.12.41',
    macAddress: 'aa:bb:cc:dd:ee:01',
    peerCount: 1,
    numberHolders: 1,
    isSelf: false,
    ...overrides
  }
}

const wifi: NetworkInterfaceInfo = { name: 'en0', ip: '192.168.1.12', netmask: '255.255.255.0' }
const wired: NetworkInterfaceInfo = { name: 'en7', ip: '169.254.12.3', netmask: '255.255.0.0' }
const unresolved: ResolvedInterface = { networkInterface: null, pinned: false }

function deck(overrides: Partial<DeckState>): DeckState {
  return {
    deckId: 1,
    playState: 'cued',
    isMaster: false,
    isSynced: false,
    isOnAir: false,
    pitch: 0,
    trackBpm: null,
    effectiveBpm: null,
    beatInMeasure: null,
    trackId: 42,
    playheadMs: null,
    reportedAt: 0,
    activeLoop: null,
    ...overrides
  }
}

function track(overrides: Partial<TrackInfo>): TrackInfo {
  return {
    trackId: 42,
    title: 'Midnight City',
    artist: 'M83',
    album: null,
    genre: null,
    key: null,
    label: null,
    comment: null,
    durationMs: 0,
    bpm: null,
    artwork: null,
    beatGrid: null,
    waveform: null,
    cues: [],
    events: [],
    ...overrides
  }
}

describe('isOnSubnet', () => {
  it('matches an address inside the adapter subnet', () => {
    expect(isOnSubnet('169.254.200.7', wired)).toBe(true)
  })

  it('rejects an address on another subnet', () => {
    expect(isOnSubnet('169.254.12.41', wifi)).toBe(false)
  })

  it('rejects malformed addresses', () => {
    expect(isOnSubnet('not-an-ip', wired)).toBe(false)
    expect(isOnSubnet('169.254.1', wired)).toBe(false)
  })
})

describe('resolveProlinkInterface', () => {
  it('returns the pinned adapter by name', () => {
    expect(resolveProlinkInterface([wifi, wired], 'en0', [device({})])).toEqual({
      networkInterface: wifi,
      pinned: true
    })
  })

  it('reports a pinned adapter that is gone', () => {
    expect(resolveProlinkInterface([wifi], 'en7', [])).toEqual({
      networkInterface: null,
      pinned: true
    })
  })

  it('picks the adapter on the first physical device subnet when automatic', () => {
    const devices = [device({ name: 'Decktector', isSelf: true, ip: '192.168.1.12' }), device({})]
    expect(resolveProlinkInterface([wifi, wired], '', devices)).toEqual({
      networkInterface: wired,
      pinned: false
    })
  })

  it('resolves nothing before any device shows up', () => {
    expect(resolveProlinkInterface([wifi, wired], '', [])).toEqual(unresolved)
  })
})

describe('discoverySteps', () => {
  const states = (steps: ReturnType<typeof discoverySteps>) => steps.map((step) => step.state)

  it('waits on discovery while nothing is on the network', () => {
    const steps = discoverySteps({
      networkState: 'searching',
      devices: [],
      resolvedInterface: unresolved,
      fetchingDeckIds: []
    })
    expect(states(steps)).toEqual(['done', 'active', 'pending', 'pending'])
  })

  it('leaves everything pending while the engine is stopped', () => {
    const steps = discoverySteps({
      networkState: 'offline',
      devices: [],
      resolvedInterface: unresolved,
      fetchingDeckIds: []
    })
    expect(states(steps)).toEqual(['pending', 'pending', 'pending', 'pending'])
  })

  it('claims a player number once a player is found', () => {
    const steps = discoverySteps({
      networkState: 'connected',
      devices: [device({}), device({ name: 'DJM-A9', deviceNumber: 33, kind: 'mixer' })],
      resolvedInterface: unresolved,
      fetchingDeckIds: []
    })
    expect(states(steps)).toEqual(['done', 'done', 'active', 'pending'])
    expect(steps[1].detail).toBe('1 player, 1 mixer')
    expect(steps[2].detail).toBe('Claiming a free player number…')
  })

  it('does not count a mixer alone as a reason to join', () => {
    const steps = discoverySteps({
      networkState: 'connected',
      devices: [device({ name: 'DJM-A9', deviceNumber: 33, kind: 'mixer' })],
      resolvedInterface: unresolved,
      fetchingDeckIds: []
    })
    expect(steps[2].state).toBe('pending')
  })

  it('says when the pinned adapter is missing', () => {
    const steps = discoverySteps({
      networkState: 'connected',
      devices: [device({})],
      resolvedInterface: { networkInterface: null, pinned: true },
      fetchingDeckIds: []
    })
    expect(steps[2].detail).toBe('The chosen network interface is not available')
  })

  it('names the virtual number, adapter and metadata route once joined', () => {
    const devices = [
      device({}),
      device({ deviceNumber: 2 }),
      device({ deviceNumber: 3 }),
      device({ deviceNumber: 4 }),
      device({ name: 'Decktector', isSelf: true, deviceNumber: 5, ip: '169.254.12.3' })
    ]
    const steps = discoverySteps({
      networkState: 'connected',
      devices,
      resolvedInterface: { networkInterface: wired, pinned: false },
      fetchingDeckIds: []
    })
    expect(states(steps)).toEqual(['done', 'done', 'done', 'done'])
    expect(steps[1].detail).toBe('4 players')
    expect(steps[2].detail).toBe('Joined as player #5 on en7 (169.254.12.3)')
    expect(steps[3].detail).toBe('NFS only — players 1–4 are taken')
  })

  it('joins under its own number, not the one of another Decktector', () => {
    const other = device({ name: 'decktector', deviceNumber: 7, macAddress: 'aa:00:00:00:00:07' })
    const own = device({ name: 'decktector', deviceNumber: 8, isSelf: true })

    const join = (devices: DiscoveredDevice[]): string | undefined =>
      discoverySteps({
        networkState: 'connected',
        devices,
        resolvedInterface: unresolved,
        fetchingDeckIds: []
      }).find((step) => step.id === 'join')?.detail

    expect(join([device({}), other, own])).toBe('Joined as player #8')
    expect(join([device({}), other])).toBe('Claiming a free player number…')
  })

  it('tells this computer from another one running Decktector', () => {
    const other = device({ name: 'decktector', deviceNumber: 7 })
    expect(describeVirtualDevice({ ...other, isSelf: true })).toContain('This computer')
    expect(describeVirtualDevice(other)).toBe('Decktector on another computer')
  })

  it('reports both metadata routes on a low virtual number', () => {
    const steps = discoverySteps({
      networkState: 'connected',
      devices: [device({}), device({ name: 'Decktector', isSelf: true, deviceNumber: 2 })],
      resolvedInterface: unresolved,
      fetchingDeckIds: []
    })
    expect(steps[3].detail).toBe('NFS + dbserver')
  })

  it('stops counting as joined once only our own keep-alive is left', () => {
    const steps = discoverySteps({
      networkState: 'searching',
      devices: [device({ name: 'Decktector', isSelf: true, deviceNumber: 5 })],
      resolvedInterface: unresolved,
      fetchingDeckIds: []
    })
    expect(states(steps)).toEqual(['done', 'active', 'pending', 'pending'])
  })

  it('shows metadata fetching in progress', () => {
    const steps = discoverySteps({
      networkState: 'connected',
      devices: [device({}), device({ name: 'Decktector', isSelf: true, deviceNumber: 5 })],
      resolvedInterface: unresolved,
      fetchingDeckIds: [1, 3]
    })
    expect(steps[3].state).toBe('active')
    expect(steps[3].detail).toBe('Fetching track info from #1, #3…')
  })
})

describe('playerTrackStatus', () => {
  it('waits for a first status packet', () => {
    expect(playerTrackStatus(undefined, undefined)).toEqual({ kind: 'waiting' })
  })

  it('reports an empty player', () => {
    expect(playerTrackStatus(deck({ trackId: null, playState: 'empty' }), null)).toEqual({
      kind: 'empty'
    })
  })

  it('is fetching while the loaded track has no metadata yet', () => {
    expect(playerTrackStatus(deck({}), null)).toEqual({ kind: 'fetching' })
  })

  it('is fetching while the metadata shown is for the previous track', () => {
    expect(playerTrackStatus(deck({ trackId: 7 }), track({}))).toEqual({ kind: 'fetching' })
  })

  it('shows the loaded track', () => {
    expect(playerTrackStatus(deck({}), track({}))).toEqual({
      kind: 'loaded',
      title: 'Midnight City',
      artist: 'M83'
    })
  })
})

describe('formatElapsed', () => {
  it('rounds to the coarsest whole unit', () => {
    expect(formatElapsed(200)).toBe('1s')
    expect(formatElapsed(42_000)).toBe('42s')
    expect(formatElapsed(4 * 60_000 + 30_000)).toBe('4m')
    expect(formatElapsed(2 * 3_600_000)).toBe('2h')
  })
})

describe('nextLastSeenAt', () => {
  const player = device({})
  const own = device({ name: 'Decktector', isSelf: true, deviceNumber: 5 })

  it('stays unset until gear shows up', () => {
    expect(nextLastSeenAt([], [own], null, 1_000)).toBeNull()
  })

  it('stamps every list that holds gear', () => {
    expect(nextLastSeenAt([], [player, own], null, 1_000)).toBe(1_000)
  })

  it('stamps the update that drops the last piece of gear', () => {
    expect(nextLastSeenAt([player, own], [own], 1_000, 9_000)).toBe(9_000)
  })

  it('keeps the stamp while gear stays away', () => {
    expect(nextLastSeenAt([own], [], 9_000, 20_000)).toBe(9_000)
  })
})
