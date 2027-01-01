import { LINEUP_VIEW_OPTIONS, useSettings } from '../state/settings'
import { ChoiceRow } from './SettingControls'

/** How much of the running order the header shows — each screen keeps its own choice. */
export function LineupReadoutSetting(): React.JSX.Element {
  const lineupView = useSettings((s) => s.lineupView)
  const update = useSettings((s) => s.update)

  return (
    <ChoiceRow
      label="Header readout"
      hint="How much of the running order sits under the clock"
      value={lineupView}
      options={LINEUP_VIEW_OPTIONS}
      onChange={(value) => update('lineupView', value)}
    />
  )
}
