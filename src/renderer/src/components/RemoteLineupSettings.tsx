import { LineupReadoutSetting } from './LineupReadoutSetting'

/** The remote view's Line up tab: the night itself is edited in the app, and only shown here. */
export function RemoteLineupSettings(): React.JSX.Element {
  return (
    <section className="settings-section">
      <h3>Lineup</h3>
      <LineupReadoutSetting />
      <p className="setting-hint">The lineup follows the one set in the Decktector app.</p>
    </section>
  )
}
