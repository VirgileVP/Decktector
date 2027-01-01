import { createRoute, SPEED_MASTERS, speedMastersOfOthers } from '../lib/ma2-output-config'
import type { Ma2RouteStatus, SpeedMasterRoute } from '../model'
import { TempoSourceSelect } from './TempoSourceSelect'

interface Ma2RouteRowProps {
  route: SpeedMasterRoute
  /** Speed Masters the other routes use. */
  taken: ReadonlySet<number>
  /** BPM last sent, `null` until one is. */
  bpm: number | null
  connectedDeckIds: ReadonlySet<number>
  onChange: (route: SpeedMasterRoute) => void
  onRemove: () => void
}

function Ma2RouteRow({
  route,
  taken,
  bpm,
  connectedDeckIds,
  onChange,
  onRemove
}: Ma2RouteRowProps): React.JSX.Element {
  const sourceName = route.source.type === 'master' ? 'Master' : `Deck ${route.source.deckId}`
  return (
    <li className="tempo-item">
      <div className="tempo-line">
        <TempoSourceSelect
          label={`Source for Speed Master 3.${route.speedMaster}`}
          source={route.source}
          connectedDeckIds={connectedDeckIds}
          onChange={(source) => onChange({ ...route, source })}
        />
        <span className="tempo-route-arrow" aria-hidden="true">
          →
        </span>
        <select
          className="setting-text-input tempo-select"
          aria-label={`Speed Master for ${sourceName}`}
          value={route.speedMaster}
          onChange={(event) => onChange({ ...route, speedMaster: Number(event.target.value) })}
        >
          {SPEED_MASTERS.map((speedMaster) => (
            <option key={speedMaster} value={speedMaster} disabled={taken.has(speedMaster)}>
              {taken.has(speedMaster) ? `3.${speedMaster} — in use` : `3.${speedMaster}`}
            </option>
          ))}
        </select>
        <span className="setting-hint tempo-route-bpm">{bpm === null ? '' : `${bpm} BPM`}</span>
        <button
          type="button"
          className="tempo-icon-btn"
          aria-label={`Delete Speed Master 3.${route.speedMaster}`}
          title="Delete Speed Master"
          onClick={onRemove}
        >
          ×
        </button>
      </div>
    </li>
  )
}

interface Ma2RoutesEditorProps {
  routes: readonly SpeedMasterRoute[]
  statuses: readonly Ma2RouteStatus[]
  connectedDeckIds: ReadonlySet<number>
  onChange: (routes: SpeedMasterRoute[]) => void
}

/** Which deck each grandMA2 Speed Master follows. */
export function Ma2RoutesEditor({
  routes,
  statuses,
  connectedDeckIds,
  onChange
}: Ma2RoutesEditorProps): React.JSX.Element {
  const allUsed = routes.length >= SPEED_MASTERS.length
  const add = (): void => {
    const route = createRoute(crypto.randomUUID(), routes)
    if (route !== null) onChange([...routes, route])
  }

  return (
    <div className="tempo-card">
      <div className="tempo-card-head">
        <span className="setting-label">Speed Masters</span>
        <button type="button" className="setting-btn" disabled={allUsed} onClick={add}>
          Add Speed Master
        </button>
      </div>
      {routes.length === 0 ? (
        <p className="setting-hint tempo-empty">
          <strong>No Speed Masters yet</strong> — add one and pick the deck it should follow.
        </p>
      ) : (
        <ul className="tempo-list">
          {routes.map((route) => (
            <Ma2RouteRow
              key={route.id}
              route={route}
              taken={speedMastersOfOthers(routes, route.id)}
              bpm={statuses.find((status) => status.routeId === route.id)?.bpm ?? null}
              connectedDeckIds={connectedDeckIds}
              onChange={(changed) =>
                onChange(routes.map((other) => (other.id === changed.id ? changed : other)))
              }
              onRemove={() => onChange(routes.filter((other) => other.id !== route.id))}
            />
          ))}
        </ul>
      )}
    </div>
  )
}
