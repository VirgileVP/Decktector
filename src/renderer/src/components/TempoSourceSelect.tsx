import { DECK_SOURCE_IDS, optionValueToSource, sourceToOptionValue } from '../lib/tempo-messages'
import type { TempoSource } from '../model'

interface TempoSourceSelectProps {
  label: string
  source: TempoSource
  connectedDeckIds: ReadonlySet<number>
  onChange: (source: TempoSource) => void
}

/** Picks whose tempo to follow: the master, or one deck. */
export function TempoSourceSelect({
  label,
  source,
  connectedDeckIds,
  onChange
}: TempoSourceSelectProps): React.JSX.Element {
  return (
    <select
      className="setting-text-input tempo-select"
      aria-label={label}
      value={sourceToOptionValue(source)}
      onChange={(event) => onChange(optionValueToSource(event.target.value))}
    >
      <option value="master">Master</option>
      {DECK_SOURCE_IDS.map((deckId) => {
        const connected = connectedDeckIds.has(deckId)
        return (
          <option
            key={deckId}
            value={sourceToOptionValue({ type: 'deck', deckId })}
            className={connected ? undefined : 'tempo-option-offline'}
          >
            {connected ? `Deck ${deckId}` : `Deck ${deckId} — not connected`}
          </option>
        )
      })}
    </select>
  )
}
