import type { Ma2OutputConfig, Ma2OutputStatus, Ma2Resend, SpeedMasterRoute } from '../model'
import { isRecord } from './is-record'
import { isPort } from './port'
import { MASTER_SOURCE, parseSelectableSource } from './tempo-messages'
import { uniqueById } from './tempo-output-config'

const SPEED_MASTER_COUNT = 16

/** The N of each Speed Master 3.N a route can drive. */
export const SPEED_MASTERS: readonly number[] = Array.from(
  { length: SPEED_MASTER_COUNT },
  (_, index) => index + 1
)

/** Off, pointing at a grandMA2 onPC on this machine, with the master on Speed Master 3.1. */
export const DEFAULT_MA2_OUTPUT: Ma2OutputConfig = {
  enabled: false,
  host: '127.0.0.1',
  port: 30000,
  user: '',
  routes: [{ id: 'default', source: MASTER_SOURCE, speedMaster: 1 }]
}

function parseRoute(raw: unknown): SpeedMasterRoute | null {
  if (!isRecord(raw) || typeof raw.id !== 'string') return null
  const source = parseSelectableSource(raw.source)
  const speedMaster = SPEED_MASTERS.find((candidate) => candidate === raw.speedMaster)
  if (source === null || speedMaster === undefined) return null
  return { id: raw.id, source, speedMaster }
}

/** An emptied list is a choice; one with nothing usable in it is not. */
function sanitizeRoutes(raw: unknown): SpeedMasterRoute[] {
  if (!Array.isArray(raw)) return DEFAULT_MA2_OUTPUT.routes
  const routes = uniqueById(raw.flatMap((entry) => parseRoute(entry) ?? []))
  return routes.length === 0 && raw.length > 0 ? DEFAULT_MA2_OUTPUT.routes : routes
}

/**
 * Rebuilds the config from untrusted input; each invalid field gets its
 * default. An address or a user the backend cannot use is kept: the output
 * status says what is wrong with it.
 */
export function sanitizeMa2Output(raw: unknown): Ma2OutputConfig {
  if (!isRecord(raw)) return DEFAULT_MA2_OUTPUT
  return {
    enabled: typeof raw.enabled === 'boolean' ? raw.enabled : DEFAULT_MA2_OUTPUT.enabled,
    host: typeof raw.host === 'string' ? raw.host : DEFAULT_MA2_OUTPUT.host,
    port: isPort(raw.port) ? raw.port : DEFAULT_MA2_OUTPUT.port,
    user: typeof raw.user === 'string' ? raw.user : DEFAULT_MA2_OUTPUT.user,
    routes: sanitizeRoutes(raw.routes)
  }
}

/** The stored password, or none when storage held anything but a string. */
export function parseMa2Password(raw: unknown): string {
  return typeof raw === 'string' ? raw : ''
}

/**
 * Speed Masters used by the routes other than `routeId`. The backend refuses
 * the whole config when two routes share one, so the editor does not offer them.
 */
export function speedMastersOfOthers(
  routes: readonly SpeedMasterRoute[],
  routeId: string
): ReadonlySet<number> {
  return new Set(routes.filter((route) => route.id !== routeId).map((route) => route.speedMaster))
}

/** A route from the master to the first free Speed Master; `null` once all are used. */
export function createRoute(
  id: string,
  existing: readonly SpeedMasterRoute[]
): SpeedMasterRoute | null {
  const taken = new Set(existing.map((route) => route.speedMaster))
  const speedMaster = SPEED_MASTERS.find((candidate) => !taken.has(candidate))
  return speedMaster === undefined ? null : { id, source: MASTER_SOURCE, speedMaster }
}

/** Line saying where the output stands with the console. */
export function describeMa2Status(
  status: Ma2OutputStatus,
  config: Ma2OutputConfig,
  passwordError: string | null
): string {
  if (!config.enabled) return 'Off'
  // The backend stops the output over such a password, and only reports "off".
  if (passwordError !== null) return 'Not sending — the password cannot be used'
  switch (status.state) {
    case 'off':
      return 'Off'
    case 'invalid':
      return `Not sending — ${status.message ?? 'check the settings below'}`
    case 'connecting':
      return 'Connecting to the console…'
    case 'connected':
      return 'Connected'
    case 'loginUnconfirmed':
      return 'Sending BPM — the console did not confirm the login, so check that the Speed Masters follow'
    case 'loginRefused':
      return 'Login refused — check the user and the password. Tries again every 30 seconds; switch the output off and on to try now.'
    case 'disconnected':
      return `Disconnected — ${status.message ?? 'the console is unreachable'}. Reconnects by itself.`
  }
}

/** Line under the button that sends the master's last BPM again. */
export function describeMa2Resend(resend: Ma2Resend): string {
  switch (resend.type) {
    case 'notConnected':
      return 'Available once connected to the console'
    case 'noMasterRoute':
      return 'No Speed Master follows the Master'
    case 'decksInUse':
      return 'Available when no deck is playing or on air'
    case 'noBpmYet':
      return 'The Master has not played yet'
    case 'ready':
      return `Sends ${resend.bpm} BPM to the Speed Masters that follow the Master`
  }
}
