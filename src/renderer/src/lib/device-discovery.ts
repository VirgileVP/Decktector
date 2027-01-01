import type {
  DeckState,
  DiscoveredDevice,
  NetworkInterfaceInfo,
  NetworkState,
  TrackInfo
} from '../model'

/** Name every Decktector announces itself under on the network (`DEVICE_NAME` engine-side). */
const VIRTUAL_DEVICE_NAME = 'decktector'

/** Highest player number a CDJ answers dbserver queries for; above it only NFS reads work. */
const DBSERVER_MAX_PLAYER_NUMBER = 4

/** Any Decktector rather than gear: this one (`isSelf`), or another computer's. */
export function isVirtualDevice(device: DiscoveredDevice): boolean {
  return device.name.toLowerCase() === VIRTUAL_DEVICE_NAME
}

function hasGear(devices: readonly DiscoveredDevice[]): boolean {
  return devices.some((device) => !isVirtualDevice(device))
}

/**
 * When real gear was last on the network, after a device-list update.
 *
 * Decktector's own keep-alive stays in the list once the players are gone, so
 * it does not count. A list that drops the last piece of gear also stamps
 * "now": the gear was there right up to this update, however long ago the
 * previous one arrived.
 */
export function nextLastSeenAt(
  previous: readonly DiscoveredDevice[],
  next: readonly DiscoveredDevice[],
  lastSeenAt: number | null,
  nowMs: number
): number | null {
  return hasGear(next) || hasGear(previous) ? nowMs : lastSeenAt
}

/** Where one step of getting onto the network stands. */
export type StepState = 'done' | 'active' | 'pending'

export interface DiscoveryStep {
  id: 'listen' | 'discover' | 'join' | 'metadata'
  label: string
  /** One line on what is happening, or what will happen, in this step. */
  detail: string
  state: StepState
}

/** The adapter Pro DJ Link presence is bound to, and how it was chosen. */
export interface ResolvedInterface {
  /** `null` when no adapter matches — the pinned one is gone, or nothing has been found to match yet. */
  networkInterface: NetworkInterfaceInfo | null
  pinned: boolean
}

function ipv4ToNumber(ip: string): number | null {
  const parts = ip.split('.')
  if (parts.length !== 4) return null
  let value = 0
  for (const part of parts) {
    const octet = Number(part)
    if (!Number.isInteger(octet) || octet < 0 || octet > 255 || part.trim() === '') return null
    value = value * 256 + octet
  }
  return value
}

/** Whether `ip` sits on `networkInterface`'s subnet. */
export function isOnSubnet(ip: string, networkInterface: NetworkInterfaceInfo): boolean {
  const address = ipv4ToNumber(ip)
  const own = ipv4ToNumber(networkInterface.ip)
  const mask = ipv4ToNumber(networkInterface.netmask)
  if (address === null || own === null || mask === null) return false
  // `>>> 0` keeps the bitwise results unsigned so they compare as plain numbers.
  return (address & mask) >>> 0 === (own & mask) >>> 0
}

/**
 * Mirrors the engine's interface pick for display: the pinned adapter by name,
 * or else the first adapter on the subnet of the first physical device seen.
 */
export function resolveProlinkInterface(
  interfaces: readonly NetworkInterfaceInfo[],
  preferredName: string,
  devices: readonly DiscoveredDevice[]
): ResolvedInterface {
  if (preferredName !== '') {
    return {
      networkInterface: interfaces.find((candidate) => candidate.name === preferredName) ?? null,
      pinned: true
    }
  }
  const peer = devices.find((device) => !isVirtualDevice(device))
  return {
    networkInterface:
      peer === undefined
        ? null
        : (interfaces.find((candidate) => isOnSubnet(peer.ip, candidate)) ?? null),
    pinned: false
  }
}

function plural(count: number, noun: string): string {
  return `${count} ${noun}${count === 1 ? '' : 's'}`
}

function describeFound(devices: readonly DiscoveredDevice[]): string {
  const players = devices.filter((d) => d.kind === 'player').length
  const mixers = devices.filter((d) => d.kind === 'mixer').length
  const others = devices.length - players - mixers
  const parts = [
    players > 0 ? plural(players, 'player') : null,
    mixers > 0 ? plural(mixers, 'mixer') : null,
    others > 0 ? plural(others, 'other device') : null
  ].filter((part) => part !== null)
  return parts.join(', ')
}

export interface DiscoveryInput {
  networkState: NetworkState
  devices: readonly DiscoveredDevice[]
  resolvedInterface: ResolvedInterface
  /** Players whose track is loaded but whose metadata has not arrived yet. */
  fetchingDeckIds: readonly number[]
}

/** How Decktector reads track metadata given the player number it holds. */
export function metadataRoute(virtualNumber: number): string {
  return virtualNumber <= DBSERVER_MAX_PLAYER_NUMBER
    ? 'NFS + dbserver'
    : 'NFS only — players 1–4 are taken'
}

/** What a Decktector's entry says about itself in the device list. */
export function describeVirtualDevice(device: DiscoveredDevice): string {
  return device.isSelf
    ? `This computer · ${metadataRoute(device.deviceNumber)}`
    : 'Decktector on another computer'
}

/** The four stages between launching and reading track metadata, in order. */
export function discoverySteps({
  networkState,
  devices,
  resolvedInterface,
  fetchingDeckIds
}: DiscoveryInput): DiscoveryStep[] {
  const listening = networkState !== 'offline'
  const gear = devices.filter((device) => !isVirtualDevice(device))
  const players = gear.filter((device) => device.kind === 'player')
  const virtualDevice = devices.find((device) => device.isSelf)
  const adapter = resolvedInterface.networkInterface

  const listen: DiscoveryStep = {
    id: 'listen',
    label: 'Listen',
    detail: listening ? 'Listening for keep-alives on UDP 50000' : 'Network engine stopped',
    state: listening ? 'done' : 'pending'
  }

  const discover: DiscoveryStep =
    gear.length > 0
      ? { id: 'discover', label: 'Find gear', detail: describeFound(gear), state: 'done' }
      : {
          id: 'discover',
          label: 'Find gear',
          detail: 'Waiting for a CDJ, XDJ or DJM to announce itself…',
          state: listening ? 'active' : 'pending'
        }

  // Our own keep-alive lingers once the players leave: joined only counts
  // while there is a player to have joined.
  const joined = virtualDevice !== undefined && players.length > 0

  let join: DiscoveryStep
  if (virtualDevice !== undefined && joined) {
    join = {
      id: 'join',
      label: 'Join',
      detail:
        adapter === null
          ? `Joined as player #${virtualDevice.deviceNumber}`
          : `Joined as player #${virtualDevice.deviceNumber} on ${adapter.name} (${adapter.ip})`,
      state: 'done'
    }
  } else if (players.length > 0) {
    join = {
      id: 'join',
      label: 'Join',
      detail:
        resolvedInterface.pinned && adapter === null
          ? 'The chosen network interface is not available'
          : 'Claiming a free player number…',
      state: 'active'
    }
  } else {
    join = {
      id: 'join',
      label: 'Join',
      detail: 'Takes a free player number once a player shows up',
      state: 'pending'
    }
  }

  let metadata: DiscoveryStep
  if (virtualDevice === undefined || !joined) {
    metadata = {
      id: 'metadata',
      label: 'Read tracks',
      detail: 'Reads titles, waveforms and cues from the players’ media',
      state: 'pending'
    }
  } else {
    const route = metadataRoute(virtualDevice.deviceNumber)
    metadata =
      fetchingDeckIds.length > 0
        ? {
            id: 'metadata',
            label: 'Read tracks',
            detail: `Fetching track info from ${fetchingDeckIds.map((id) => `#${id}`).join(', ')}…`,
            state: 'active'
          }
        : { id: 'metadata', label: 'Read tracks', detail: route, state: 'done' }
  }

  return [listen, discover, join, metadata]
}

/** What Decktector knows about the track on one player. */
export type PlayerTrackStatus =
  | { kind: 'waiting' }
  | { kind: 'empty' }
  | { kind: 'fetching' }
  | { kind: 'loaded'; title: string; artist: string | null }

export function playerTrackStatus(
  deck: DeckState | undefined,
  track: TrackInfo | null | undefined
): PlayerTrackStatus {
  if (deck === undefined) return { kind: 'waiting' }
  if (deck.trackId === null || deck.playState === 'empty') return { kind: 'empty' }
  if (track === null || track === undefined || track.trackId !== deck.trackId) {
    return { kind: 'fetching' }
  }
  return { kind: 'loaded', title: track.title, artist: track.artist }
}

const MS_PER_MINUTE = 60_000
const MS_PER_HOUR = 3_600_000

/** Coarse "how long ago", client-observed — the protocol gives us no failure
 *  reason, so this is honestly just "since we last saw any device", not a
 *  diagnosis. */
export function formatElapsed(ms: number): string {
  if (ms < MS_PER_MINUTE) return `${Math.max(1, Math.floor(ms / 1000))}s`
  if (ms < MS_PER_HOUR) return `${Math.floor(ms / MS_PER_MINUTE)}m`
  return `${Math.floor(ms / MS_PER_HOUR)}h`
}
