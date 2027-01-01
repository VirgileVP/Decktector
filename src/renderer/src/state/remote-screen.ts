import { isTauri } from '@tauri-apps/api/core'
import { create } from 'zustand'

import { loadDeckView, parseDeckView, saveDeckView, type DeckView } from '../lib/deck-view'
import { isRecord } from '../lib/is-record'
import { remoteResourceUrl } from '../lib/remote-url'
import {
  DECK_VIEW_TOGGLE_KEYS,
  DEFAULT_SETTINGS,
  mergePersistedSettings,
  useSettings,
  type Settings
} from './settings'

/**
 * In a remote browser opened with a named screen's code: the display settings
 * the app keeps for that screen, loaded before the first render and saved back
 * as they change. A guest's browser keeps its own, as it always did.
 */

const SCREEN_PATH = '/screen'
/** How long to hold the first render for the settings before going without. */
const LOAD_TIMEOUT_MS = 3_000
/** Groups the steps of one slider drag into a single save. */
const SAVE_DELAY_MS = 400
/** Wait before trying again after a save the app did not get. */
const SAVE_RETRY_MS = 5_000

/** What a screen shows and how — never what the app does with its outputs or network. */
const SCREEN_SETTING_KEYS = [
  'theme',
  'waveformSaturation',
  'waveformMirrored',
  'waveformOverviewMirrored',
  'waveformOverviewSaturation',
  'waveformOverviewHeight',
  'waveformSmoothing',
  'waveformPlayheadPosition',
  'dimIdleDecks',
  'enlargeOnAirDeck',
  'onAirSource',
  'uiScale',
  'lineupView',
  'deckCueListWidth',
  'deckEventListWidth',
  'deckLabels',
  'deckOrder',
  ...DECK_VIEW_TOGGLE_KEYS
] as const satisfies readonly (keyof Settings)[]

export type ScreenSettings = Pick<Settings, (typeof SCREEN_SETTING_KEYS)[number]>

export interface ScreenDisplay {
  settings: ScreenSettings
  deckView: DeckView
}

/** Name of the screen this browser opened; `null` for a guest and in the app. */
export const useRemoteScreenStore = create<{ name: string | null }>(() => ({ name: null }))

export function pickScreenSettings(settings: Settings): ScreenSettings {
  return Object.fromEntries(
    SCREEN_SETTING_KEYS.map((key) => [key, settings[key]])
  ) as unknown as ScreenSettings
}

/** Reads what the app kept, laid over `current`. Anything of the wrong kind is left out. */
export function parseScreenDisplay(raw: unknown, current: Settings): ScreenDisplay | null {
  if (!isRecord(raw) || !isRecord(raw.settings)) return null
  const stored = raw.settings
  const known = Object.fromEntries(
    SCREEN_SETTING_KEYS.filter((key) => typeof stored[key] === typeof DEFAULT_SETTINGS[key]).map(
      (key) => [key, stored[key]]
    )
  )
  return {
    settings: pickScreenSettings(
      mergePersistedSettings({ ...pickScreenSettings(current), ...known }, current)
    ),
    deckView: parseDeckView(typeof raw.deckView === 'string' ? raw.deckView : null)
  }
}

/** What became of a save: `refused` means the screen is gone, so there is no point trying again. */
export type SaveResult = 'saved' | 'failed' | 'refused'

export interface ScreenSaver {
  /** Saves shortly, if what `read` returns is not what was last saved. */
  schedule: () => void
  /** Saves at once whatever is still waiting. */
  flush: () => void
}

/** Sends `read()` through `send`, one at a time and always ending on the latest. */
export function createScreenSaver(
  read: () => string,
  send: (body: string) => Promise<SaveResult>,
  lastSaved: string | null
): ScreenSaver {
  let saved = lastSaved
  let timer: ReturnType<typeof setTimeout> | null = null
  let sending = false
  let refused = false

  const arm = (delay: number): void => {
    if (timer !== null) clearTimeout(timer)
    timer = setTimeout(() => void save(), delay)
  }

  const save = async (): Promise<void> => {
    if (timer !== null) clearTimeout(timer)
    timer = null
    const body = read()
    if (sending || refused || body === saved) return
    sending = true
    const result = await send(body)
    sending = false
    if (result === 'refused') {
      refused = true
      return
    }
    if (result === 'saved') saved = body
    // Changed meanwhile, or not received: either way there is still a save to make.
    if (read() !== saved) arm(result === 'saved' ? 0 : SAVE_RETRY_MS)
  }

  return {
    schedule: () => arm(SAVE_DELAY_MS),
    flush: () => {
      if (timer !== null) void save()
    }
  }
}

let saver: ScreenSaver | null = null

/** To call when the deck layout changes; it lives outside the settings store. */
export function noteDeckViewChanged(): void {
  saver?.schedule()
}

function readDisplay(): string {
  const display: ScreenDisplay = {
    settings: pickScreenSettings(useSettings.getState()),
    deckView: loadDeckView()
  }
  return JSON.stringify(display)
}

async function sendDisplay(body: string): Promise<SaveResult> {
  try {
    const response = await fetch(remoteResourceUrl(window.location, SCREEN_PATH), {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body
    })
    if (response.ok) return 'saved'
    console.error('The app refused the display settings:', response.status)
    return response.status >= 500 ? 'failed' : 'refused'
  } catch (error) {
    console.error('Failed to save the display settings:', error)
    return 'failed'
  }
}

/**
 * Applies the settings kept for this browser's screen, if it has one, and
 * from then on saves every change. `mirrorOnly` is for a pop-out panel: it
 * shows the screen's settings but leaves saving to the main page.
 *
 * Nothing is ever saved after a failed load, which would replace the screen's
 * settings with whatever this browser happened to hold.
 */
export async function openRemoteScreen(mirrorOnly: boolean): Promise<void> {
  if (isTauri()) return
  let reply: unknown
  // Not `AbortSignal.timeout`, which older tablets lack.
  const abort = new AbortController()
  const timeout = setTimeout(() => abort.abort(), LOAD_TIMEOUT_MS)
  try {
    const response = await fetch(remoteResourceUrl(window.location, SCREEN_PATH), {
      signal: abort.signal
    })
    // 204: a guest's link, with no screen behind it.
    if (response.status !== 200) return
    reply = await response.json()
  } catch (error) {
    console.error("Failed to load this screen's settings:", error)
    return
  } finally {
    clearTimeout(timeout)
  }
  if (!isRecord(reply) || typeof reply.name !== 'string') return

  const display = parseScreenDisplay(reply.display, useSettings.getState())
  if (display) {
    useSettings.setState(display.settings)
    saveDeckView(display.deckView)
  }
  useRemoteScreenStore.setState({ name: reply.name })
  if (mirrorOnly) return

  saver = createScreenSaver(readDisplay, sendDisplay, display ? readDisplay() : null)
  useSettings.subscribe(saver.schedule)
  window.addEventListener('pagehide', saver.flush)
  // A new screen starts from what this browser already shows.
  if (!display) saver.schedule()
}
