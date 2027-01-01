import { describe, expect, it } from 'vitest'

import { waveformColor } from './waveform-color'

describe('waveformColor', () => {
  it('shows the rekordbox color as is at full saturation', () => {
    expect(waveformColor([255, 36, 109], 1)).toBe('rgb(255,36,109)')
  })

  it('fades to white as saturation drops', () => {
    expect(waveformColor([255, 55, 155], 0.5)).toBe('rgb(255,155,205)')
    expect(waveformColor([255, 36, 109], 0)).toBe('rgb(255,255,255)')
  })
})
