import { describe, expect, it } from 'vitest'

import {
  DECK_VIEW_PRESETS,
  DEFAULT_SETTINGS,
  mergePersistedSettings,
  pickDeckViewToggles
} from './settings'

describe('mergePersistedSettings', () => {
  it('defaults the on-air source to auto', () => {
    expect(DEFAULT_SETTINGS.onAirSource).toBe('auto')
    expect(mergePersistedSettings({}, DEFAULT_SETTINGS).onAirSource).toBe('auto')
    expect(mergePersistedSettings(null, DEFAULT_SETTINGS).onAirSource).toBe('auto')
  })

  it('restores a stored on-air source', () => {
    expect(mergePersistedSettings({ onAirSource: 'mixer' }, DEFAULT_SETTINGS).onAirSource).toBe(
      'mixer'
    )
    expect(mergePersistedSettings({ onAirSource: 'playback' }, DEFAULT_SETTINGS).onAirSource).toBe(
      'playback'
    )
  })

  it('falls back to auto for an unknown stored on-air source', () => {
    for (const onAirSource of ['djm', 7, null, {}]) {
      expect(mergePersistedSettings({ onAirSource }, DEFAULT_SETTINGS).onAirSource).toBe('auto')
    }
  })

  it('leaves the timecode source manual unless follow-on-air was stored', () => {
    expect(DEFAULT_SETTINGS.timecodeFollowOnAir).toBe(false)
    expect(mergePersistedSettings({}, DEFAULT_SETTINGS).timecodeFollowOnAir).toBe(false)
    expect(
      mergePersistedSettings({ timecodeFollowOnAir: true }, DEFAULT_SETTINGS).timecodeFollowOnAir
    ).toBe(true)
  })

  it('restores a stored theme and falls back to the default for unknown ones', () => {
    expect(DEFAULT_SETTINGS.theme).toBe('original')
    expect(mergePersistedSettings({ theme: 'amber' }, DEFAULT_SETTINGS).theme).toBe('amber')
    // `neon` was the original theme's id before it was renamed.
    expect(mergePersistedSettings({ theme: 'neon' }, DEFAULT_SETTINGS).theme).toBe('original')
    expect(mergePersistedSettings({ theme: 42 }, DEFAULT_SETTINGS).theme).toBe('original')
  })

  it('restores a stored waveform playhead position and rejects unknown ones', () => {
    expect(mergePersistedSettings({}, DEFAULT_SETTINGS).waveformPlayheadPosition).toBe('center')
    expect(
      mergePersistedSettings({ waveformPlayheadPosition: 'left' }, DEFAULT_SETTINGS)
        .waveformPlayheadPosition
    ).toBe('left')
    expect(
      mergePersistedSettings({ waveformPlayheadPosition: 'right' }, DEFAULT_SETTINGS)
        .waveformPlayheadPosition
    ).toBe('center')
  })

  it('leaves the overview waveform as it was until its own settings are changed', () => {
    const merged = mergePersistedSettings({ waveformMirrored: false }, DEFAULT_SETTINGS)
    expect(merged.waveformOverviewMirrored).toBe(false)
    expect(merged.waveformOverviewSaturation).toBe(0)
    expect(merged.waveformOverviewHeight).toBe(30)
  })

  it('restores the overview waveform settings on their own', () => {
    const stored = {
      waveformMirrored: true,
      waveformOverviewMirrored: false,
      waveformOverviewSaturation: 0.6,
      waveformOverviewHeight: 80
    }
    expect(mergePersistedSettings(stored, DEFAULT_SETTINGS)).toMatchObject(stored)
  })

  it('keeps stored overview numbers within the sliders', () => {
    const read = (saturation: unknown, height: unknown): unknown[] => {
      const merged = mergePersistedSettings(
        { waveformOverviewSaturation: saturation, waveformOverviewHeight: height },
        DEFAULT_SETTINGS
      )
      return [merged.waveformOverviewSaturation, merged.waveformOverviewHeight]
    }
    expect(read(4, 9000)).toEqual([1, 120])
    expect(read(-1, 2)).toEqual([0, 30])
    expect(read('red', null)).toEqual([0, 30])
  })

  it('keeps the other stored settings and sanitizes deck labels', () => {
    const merged = mergePersistedSettings(
      { uiScale: 1.25, deckLabels: { 1: ' CH1 ', 9: 'nope' } },
      DEFAULT_SETTINGS
    )
    expect(merged.uiScale).toBe(1.25)
    expect(merged.deckLabels).toEqual({ 1: 'CH1' })
  })
})

describe('pickDeckViewToggles', () => {
  it('keeps exactly the Deck view toggles', () => {
    expect(pickDeckViewToggles(DEFAULT_SETTINGS)).toEqual(DECK_VIEW_PRESETS.full.values)
  })
})

describe('custom logo setting', () => {
  it('defaults to the built-in logo', () => {
    expect(DEFAULT_SETTINGS.customLogo).toBeNull()
    expect(mergePersistedSettings({}, DEFAULT_SETTINGS).customLogo).toBeNull()
  })

  it('restores a stored logo and drops an invalid one', () => {
    const logo = 'data:image/png;base64,iVBORw0KGgo='
    expect(mergePersistedSettings({ customLogo: logo }, DEFAULT_SETTINGS).customLogo).toBe(logo)
    expect(
      mergePersistedSettings({ customLogo: 'javascript:alert(1)' }, DEFAULT_SETTINGS).customLogo
    ).toBeNull()
  })
})
