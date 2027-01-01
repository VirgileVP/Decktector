import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it, vi } from 'vitest'

import { createTarget } from '../lib/tempo-output-config'
import type { Ma2Resend, SpeedMasterRoute } from '../model'
import { Ma2ResendRow } from './Ma2ResendRow'
import { Ma2RoutesEditor } from './Ma2RoutesEditor'
import { DraftTextRow } from './SettingControls'
import { TempoTargetsEditor } from './TempoTargetsEditor'

const routes: SpeedMasterRoute[] = [
  { id: 'a', source: { type: 'master' }, speedMaster: 1 },
  { id: 'b', source: { type: 'deck', deckId: 2 }, speedMaster: 3 }
]

function renderRoutes(shown: readonly SpeedMasterRoute[]): string {
  return renderToStaticMarkup(
    createElement(Ma2RoutesEditor, {
      routes: shown,
      statuses: [{ routeId: 'b', bpm: 128 }],
      connectedDeckIds: new Set([2]),
      onChange: vi.fn()
    })
  )
}

describe('Ma2RoutesEditor', () => {
  it('labels every control and shows the BPM last sent', () => {
    const html = renderRoutes(routes)
    expect(html).toContain('aria-label="Source for Speed Master 3.1"')
    expect(html).toContain('aria-label="Speed Master for Deck 2"')
    expect(html).toContain('aria-label="Delete Speed Master 3.3"')
    expect(html).toContain('128 BPM')
  })

  it('does not offer a Speed Master another route uses', () => {
    const first = renderRoutes(routes).split('</li>')[0]
    expect(first).toContain('<option value="3" disabled="">3.3 — in use</option>')
    expect(first).toContain('<option value="2">3.2</option>')
  })

  it('says what an empty list means', () => {
    expect(renderRoutes([])).toContain('No Speed Masters yet')
  })
})

describe('Ma2ResendRow', () => {
  function render(resend: Ma2Resend): string {
    return renderToStaticMarkup(createElement(Ma2ResendRow, { resend, onResend: vi.fn() }))
  }

  it('can be pressed only when the BPM can be sent', () => {
    expect(render({ type: 'ready', bpm: 124 })).not.toContain('disabled')
    for (const type of ['notConnected', 'noMasterRoute', 'decksInUse', 'noBpmYet'] as const) {
      expect(render({ type })).toContain('disabled')
    }
  })
})

describe('DraftTextRow', () => {
  it('ties the error to the field and hides a password', () => {
    const html = renderToStaticMarkup(
      createElement(DraftTextRow, {
        label: 'Password',
        hint: 'Hint',
        type: 'password',
        value: 'x',
        error: 'This password cannot be used: double quotes are not allowed',
        onCommit: vi.fn()
      })
    )
    const errorId = /<p id="([^"]+)"/.exec(html)?.[1]
    expect(errorId).toBeTruthy()
    expect(html).toContain(`aria-describedby="${errorId}"`)
    expect(html).toContain('aria-invalid="true"')
    expect(html).toContain('role="alert"')
    expect(html).toContain('type="password"')
  })
})

describe('TempoTargetsEditor', () => {
  it('labels the fields of a target and shows its committed values', () => {
    const html = renderToStaticMarkup(
      createElement(TempoTargetsEditor, {
        targets: [createTarget('t', [])],
        issues: [],
        onAdd: vi.fn(),
        onChange: vi.fn(),
        onRemove: vi.fn()
      })
    )
    expect(html).toContain('aria-label="Target 1 IPv4 address"')
    expect(html).toContain('value="127.0.0.1"')
    expect(html).toContain('aria-label="Target 1 port"')
    expect(html).toContain('value="8000"')
  })
})
