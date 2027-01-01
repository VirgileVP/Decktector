import { useEffect } from 'react'

import { describeMa2Status } from '../lib/ma2-output-config'
import { parsePort } from '../lib/port'
import type { Ma2OutputConfig } from '../model'
import { connectMa2OutputStatus, resendMa2MasterBpm, useMa2OutputStore } from '../state/ma2-output'
import { useSettings } from '../state/settings'
import { Ma2ResendRow } from './Ma2ResendRow'
import { Ma2RoutesEditor } from './Ma2RoutesEditor'
import { DraftTextRow, ToggleRow } from './SettingControls'
import { useConnectedDeckIds } from './useConnectedDeckIds'

function change(patch: Partial<Ma2OutputConfig>): void {
  const { ma2Output, update } = useSettings.getState()
  update('ma2Output', { ...ma2Output, ...patch })
}

/** Something that is not a port is dropped: the field goes back to the last one. */
function changePort(text: string): void {
  const port = parsePort(text)
  if (port !== null) change({ port })
}

/** Settings of the grandMA2 output: the console, the login and the Speed Masters. */
export function Ma2OutputSection(): React.JSX.Element {
  const config = useSettings((s) => s.ma2Output)
  const password = useSettings((s) => s.ma2Password)
  const update = useSettings((s) => s.update)
  const status = useMa2OutputStore((s) => s.status)
  const passwordError = useMa2OutputStore((s) => s.passwordError)
  const connectedDeckIds = useConnectedDeckIds()

  useEffect(() => connectMa2OutputStatus(), [])

  return (
    <section className="settings-section">
      <h3>grandMA2 (Telnet)</h3>
      <ToggleRow
        label="grandMA2 (Telnet)"
        hint={describeMa2Status(status, config, passwordError)}
        checked={config.enabled}
        onChange={(enabled) => change({ enabled })}
      />
      <p className="setting-hint">
        On the console: Setup → Console → Global Settings → Telnet → Login Enabled.
      </p>
      <p className="setting-hint setting-warning" role="note">
        Telnet sends the password unencrypted. Use a dedicated grandMA2 user.
      </p>
      <DraftTextRow
        label="Console address"
        hint="IPv4 address of the console — 127.0.0.1 for grandMA2 onPC on this computer"
        placeholder="192.168.1.20"
        value={config.host}
        onCommit={(host) => change({ host: host.trim() })}
      />
      <DraftTextRow
        label="Port"
        hint="30000 unless the console was set up differently"
        type="number"
        value={String(config.port)}
        onCommit={changePort}
      />
      <DraftTextRow
        label="User"
        hint="grandMA2 user to log in as"
        value={config.user}
        onCommit={(user) => change({ user })}
      />
      <DraftTextRow
        label="Password"
        hint="Password of that user — leave empty if there is none"
        type="password"
        value={password}
        error={passwordError === null ? null : `This password cannot be used: ${passwordError}`}
        onCommit={(value) => update('ma2Password', value)}
      />
      <Ma2RoutesEditor
        routes={config.routes}
        statuses={status.routes}
        connectedDeckIds={connectedDeckIds}
        onChange={(routes) => change({ routes })}
      />
      <Ma2ResendRow resend={status.resend} onResend={resendMa2MasterBpm} />
    </section>
  )
}
