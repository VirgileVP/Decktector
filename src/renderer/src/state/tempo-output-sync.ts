import { invoke } from '@tauri-apps/api/core'

import type { TempoOutputConfig } from '../model'
import { setMa2PasswordError } from './ma2-output'
import type { Settings } from './settings'

/** Builds the config the Rust side expects from the flat settings fields. */
export function toTempoOutputConfig(settings: Settings): TempoOutputConfig {
  return {
    enabled: settings.tempoOutputEnabled,
    targets: settings.tempoOutputTargets,
    messages: settings.tempoOutputMessages
  }
}

function hasChanged(settings: Settings, previous?: Settings): boolean {
  return (
    previous?.tempoOutputEnabled !== settings.tempoOutputEnabled ||
    previous?.tempoOutputTargets !== settings.tempoOutputTargets ||
    previous?.tempoOutputMessages !== settings.tempoOutputMessages
  )
}

/**
 * Pushes the tempo output settings when they changed. Whatever the form
 * holds is sent: the backend keeps what is usable and reports the rest in the
 * output status, shown next to the offending target or message.
 */
export function syncTempoOutputConfig(settings: Settings, previous?: Settings): void {
  if (!hasChanged(settings, previous)) return

  invoke('set_tempo_output_config', { config: toTempoOutputConfig(settings) }).catch((error) =>
    console.error('Failed to push the tempo output config:', error)
  )
}

/** Pushes the Ableton Link output settings when they changed. */
export function syncLinkOutputConfig(settings: Settings, previous?: Settings): void {
  if (previous?.linkOutput === settings.linkOutput) return

  invoke('set_link_output_config', { config: settings.linkOutput }).catch((error) =>
    console.error('Failed to push the Ableton Link output config:', error)
  )
}

/** Number of the last grandMA2 push, which tells a late reply from the current one. */
let latestMa2Push = 0

/**
 * Pushes the grandMA2 output settings and its password, together, when either
 * changed. The backend only rejects a password it cannot send; anything wrong
 * in the config is reported in the output status instead.
 */
export function syncMa2OutputConfig(settings: Settings, previous?: Settings): void {
  if (
    previous?.ma2Output === settings.ma2Output &&
    previous?.ma2Password === settings.ma2Password
  ) {
    return
  }

  latestMa2Push += 1
  const push = latestMa2Push
  const report = (passwordError: string | null): void => {
    if (push === latestMa2Push) setMa2PasswordError(passwordError)
  }
  // Shown next to the password field rather than logged: nothing about the
  // password belongs in the console.
  invoke('set_ma2_output_config', {
    config: settings.ma2Output,
    password: settings.ma2Password
  }).then(
    () => report(null),
    (error) => report(String(error))
  )
}
