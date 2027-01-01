import type { WaveformSegment } from '../model'

/** How strongly the played side of a colored waveform shows. */
export const PLAYED_WAVE_ALPHA = 0.32
/** How strongly the not-yet-played side shows. */
export const LIVE_WAVE_ALPHA = 0.95

/**
 * Blends a color channel toward white: a `saturation` of 1 leaves the
 * rekordbox color untouched, 0 turns it fully white — a crossfade between a
 * CDJ's "Color" and "White" waveform display modes.
 */
export function saturateChannel(channel: number, saturation: number): number {
  return Math.round(channel + (255 - channel) * (1 - saturation))
}

/** A column's rekordbox color at the given saturation, as a CSS color. */
export function waveformColor([r, g, b]: WaveformSegment['color'], saturation: number): string {
  const channels = [r, g, b].map((channel) => saturateChannel(channel, saturation))
  return `rgb(${channels.join(',')})`
}
