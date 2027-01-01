import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { DEFAULT_LINK_OUTPUT } from '../lib/link-output-config'
import { DEFAULT_MA2_OUTPUT } from '../lib/ma2-output-config'

const invoke = vi.hoisted(() => vi.fn())
vi.mock('@tauri-apps/api/core', () => ({ invoke, isTauri: () => true }))

// The store persists to `localStorage`, looked up when the module loads.
const storage = vi.hoisted(() => {
  const items = new Map<string, string>()
  const localStorage = {
    getItem: (key: string) => items.get(key) ?? null,
    setItem: (key: string, value: string) => void items.set(key, value),
    removeItem: (key: string) => void items.delete(key)
  }
  Object.assign(globalThis, { localStorage, window: { localStorage } })
  return items
})

import { useMa2OutputStore } from './ma2-output'
import { DEFAULT_SETTINGS, mergePersistedSettings, useSettings } from './settings'
import { syncLinkOutputConfig, syncMa2OutputConfig } from './tempo-output-sync'

const SECRET = 'top-secret'

describe('Link and grandMA2 settings', () => {
  it('default to off with an empty password', () => {
    expect(DEFAULT_SETTINGS.linkOutput).toEqual(DEFAULT_LINK_OUTPUT)
    expect(DEFAULT_SETTINGS.ma2Output).toEqual(DEFAULT_MA2_OUTPUT)
    expect(DEFAULT_SETTINGS.ma2Password).toBe('')
  })

  it('are persisted and restored', () => {
    const linkOutput = { enabled: true, source: { type: 'deck' as const, deckId: 2 } }
    const ma2Output = { ...DEFAULT_MA2_OUTPUT, enabled: true, host: '10.0.0.5', user: 'vj' }
    useSettings.setState({ linkOutput, ma2Output, ma2Password: SECRET })

    const stored = JSON.parse(storage.get('decktector.settings') ?? '{}').state
    const restored = mergePersistedSettings(stored, DEFAULT_SETTINGS)
    expect(restored).toMatchObject({ linkOutput, ma2Output, ma2Password: SECRET })
  })

  it('fall back to the defaults for hand-edited storage', () => {
    const merged = mergePersistedSettings(
      { linkOutput: 'on', ma2Output: 7, ma2Password: { a: 1 } },
      DEFAULT_SETTINGS
    )
    expect(merged.linkOutput).toEqual(DEFAULT_LINK_OUTPUT)
    expect(merged.ma2Output).toEqual(DEFAULT_MA2_OUTPUT)
    expect(merged.ma2Password).toBe('')
  })
})

/** An `invoke` reply to settle by hand. */
function deferReply(): { resolve: () => void; reject: (error: unknown) => void } {
  let resolve!: () => void
  let reject!: (error: unknown) => void
  invoke.mockReturnValueOnce(
    new Promise<void>((onResolve, onReject) => {
      resolve = onResolve
      reject = onReject
    })
  )
  return { resolve, reject }
}

async function settle(): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve, 0))
}

describe('pushing the outputs to the backend', () => {
  const settings = { ...DEFAULT_SETTINGS, ma2Password: SECRET }

  beforeEach(() => {
    invoke.mockReset()
    invoke.mockResolvedValue(undefined)
    useMa2OutputStore.setState({ passwordError: null })
  })
  afterEach(() => vi.restoreAllMocks())

  it('pushes the Link config on start and when it changes, not otherwise', () => {
    syncLinkOutputConfig(settings)
    expect(invoke.mock.calls).toEqual([['set_link_output_config', { config: settings.linkOutput }]])

    syncLinkOutputConfig({ ...settings, uiScale: 1.2 }, settings)
    expect(invoke).toHaveBeenCalledTimes(1)

    const linkOutput = { ...settings.linkOutput, enabled: true }
    syncLinkOutputConfig({ ...settings, linkOutput }, settings)
    expect(invoke).toHaveBeenLastCalledWith('set_link_output_config', { config: linkOutput })
  })

  it('sends the grandMA2 config and password together when either changes', () => {
    syncMa2OutputConfig(settings)
    expect(invoke.mock.calls).toEqual([
      ['set_ma2_output_config', { config: settings.ma2Output, password: SECRET }]
    ])

    syncMa2OutputConfig({ ...settings, uiScale: 1.2 }, settings)
    expect(invoke).toHaveBeenCalledTimes(1)

    syncMa2OutputConfig({ ...settings, ma2Password: 'other' }, settings)
    expect(invoke).toHaveBeenLastCalledWith('set_ma2_output_config', {
      config: settings.ma2Output,
      password: 'other'
    })

    const ma2Output = { ...settings.ma2Output, enabled: true }
    syncMa2OutputConfig({ ...settings, ma2Output }, settings)
    expect(invoke).toHaveBeenLastCalledWith('set_ma2_output_config', {
      config: ma2Output,
      password: SECRET
    })
  })

  it('keeps the reason a password was rejected until a push succeeds', async () => {
    invoke.mockRejectedValueOnce('double quotes are not allowed')
    syncMa2OutputConfig(settings)
    await settle()
    expect(useMa2OutputStore.getState().passwordError).toBe('double quotes are not allowed')

    syncMa2OutputConfig(settings)
    await settle()
    expect(useMa2OutputStore.getState().passwordError).toBeNull()
  })

  it('ignores a late reply to an older push', async () => {
    const older = deferReply()
    const newer = deferReply()
    syncMa2OutputConfig(settings)
    syncMa2OutputConfig(settings)
    newer.resolve()
    older.reject('double quotes are not allowed')
    await settle()
    expect(useMa2OutputStore.getState().passwordError).toBeNull()

    const olderSuccess = deferReply()
    const newerFailure = deferReply()
    syncMa2OutputConfig(settings)
    syncMa2OutputConfig(settings)
    newerFailure.reject('double quotes are not allowed')
    await settle()
    olderSuccess.resolve()
    await settle()
    expect(useMa2OutputStore.getState().passwordError).toBe('double quotes are not allowed')
  })

  it('never writes the password to the console', async () => {
    const spies = (['log', 'info', 'warn', 'error', 'debug'] as const).map((method) =>
      vi.spyOn(console, method).mockImplementation(() => {})
    )
    invoke.mockRejectedValue('double quotes are not allowed')
    syncMa2OutputConfig(settings)
    syncLinkOutputConfig(settings)
    await settle()
    expect(JSON.stringify(spies.flatMap((spy) => spy.mock.calls))).not.toContain(SECRET)
  })
})
