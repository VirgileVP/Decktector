import type { LinkOutputConfig, LinkOutputStatus } from '../model'
import { isRecord } from './is-record'
import { MASTER_SOURCE, parseSelectableSource } from './tempo-messages'

const BPM_DECIMALS = 1

/** The output ships off, following the tempo master. */
export const DEFAULT_LINK_OUTPUT: LinkOutputConfig = { enabled: false, source: MASTER_SOURCE }

/** Rebuilds the config from untrusted input; each invalid field gets its default. */
export function sanitizeLinkOutput(raw: unknown): LinkOutputConfig {
  if (!isRecord(raw)) return DEFAULT_LINK_OUTPUT
  return {
    enabled: typeof raw.enabled === 'boolean' ? raw.enabled : DEFAULT_LINK_OUTPUT.enabled,
    source: parseSelectableSource(raw.source) ?? DEFAULT_LINK_OUTPUT.source
  }
}

/** Line saying what the output is doing and how many Link apps are listening. */
export function describeLinkStatus(status: LinkOutputStatus, config: LinkOutputConfig): string {
  if (!config.enabled) return 'Off'
  if (!status.running) return 'Not running — if this lasts, switch the output off and on again'
  const apps = `${status.peers === 0 ? 'no' : status.peers} Link ${status.peers > 1 ? 'apps' : 'app'} connected`
  const bpm = status.bpm === null ? 'waiting for a BPM' : `${status.bpm.toFixed(BPM_DECIMALS)} BPM`
  return `On — ${apps} · ${bpm}`
}
