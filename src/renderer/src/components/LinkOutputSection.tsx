import { useEffect } from 'react'

import { describeLinkStatus } from '../lib/link-output-config'
import type { LinkOutputConfig } from '../model'
import { connectLinkOutputStatus, useLinkOutputStore } from '../state/link-output'
import { useSettings } from '../state/settings'
import { ToggleRow } from './SettingControls'
import { TempoSourceSelect } from './TempoSourceSelect'
import { useConnectedDeckIds } from './useConnectedDeckIds'

function change(patch: Partial<LinkOutputConfig>): void {
  const { linkOutput, update } = useSettings.getState()
  update('linkOutput', { ...linkOutput, ...patch })
}

/** Settings of the Ableton Link output: whether it is on, and which deck it follows. */
export function LinkOutputSection(): React.JSX.Element {
  const config = useSettings((s) => s.linkOutput)
  const status = useLinkOutputStore((s) => s.status)
  const connectedDeckIds = useConnectedDeckIds()

  useEffect(() => connectLinkOutputStatus(), [])

  return (
    <section className="settings-section">
      <h3>Ableton Link</h3>
      <ToggleRow
        label="Ableton Link"
        hint={describeLinkStatus(status, config)}
        checked={config.enabled}
        onChange={(enabled) => change({ enabled })}
      />
      <div className="setting-row">
        <span className="setting-text">
          <span className="setting-label">Source</span>
          <span className="setting-hint">
            Decktector leads: the connected Link apps follow the tempo and the bar of this deck
          </span>
        </span>
        <TempoSourceSelect
          label="Ableton Link source"
          source={config.source}
          connectedDeckIds={connectedDeckIds}
          onChange={(source) => change({ source })}
        />
      </div>
    </section>
  )
}
