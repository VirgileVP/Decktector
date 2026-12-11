import type { DiscoveredDevice, DeviceKind, NetworkInterfaceInfo } from '../model'
import { describeNumberConflict, findNumberConflicts } from '../lib/device-conflicts'
import {
  discoverySteps,
  formatElapsed,
  isVirtualDevice,
  metadataRoute,
  playerTrackStatus,
  resolveProlinkInterface,
  type PlayerTrackStatus,
  type StepState
} from '../lib/device-discovery'
import { useDevicesStore } from '../state/devices'
import { NO_NETWORK_INTERFACE, useSettings } from '../state/settings'
import { useDecktectorStore } from '../state/store'
import { useClockNow } from '../state/wall-clock'
import { ChoiceRow } from './SettingControls'

const KIND_LABELS: Record<DeviceKind, string> = {
  player: 'Player',
  mixer: 'Mixer',
  other: 'Other'
}

const STEP_STATE_LABELS: Record<StepState, string> = {
  done: 'Done',
  active: 'In progress',
  pending: 'Waiting'
}

interface DevicesPanelProps {
  networkInterfaces: readonly NetworkInterfaceInfo[]
}

/**
 * Devices tab: how far Decktector has got onto the Pro DJ Link network, the
 * adapter it uses, and everything currently broadcasting on it.
 */
export function DevicesPanel({ networkInterfaces }: DevicesPanelProps): React.JSX.Element {
  const devices = useDevicesStore((s) => s.devices)
  const lastSeenAt = useDevicesStore((s) => s.lastSeenAt)
  const networkState = useDecktectorStore((s) => s.networkState)
  const decks = useDecktectorStore((s) => s.decks)
  const tracks = useDecktectorStore((s) => s.tracks)
  const prolinkInterface = useSettings((s) => s.prolinkInterface)
  const updateSetting = useSettings((s) => s.update)

  const resolvedInterface = resolveProlinkInterface(networkInterfaces, prolinkInterface, devices)
  const sortedDevices = [...devices].sort((a, b) => a.deviceNumber - b.deviceNumber)
  const trackStatuses = new Map(
    sortedDevices
      .filter((device) => device.kind === 'player' && !isVirtualDevice(device))
      .map((device) => [
        device.deviceNumber,
        playerTrackStatus(decks[device.deviceNumber], tracks[device.deviceNumber])
      ])
  )
  const fetchingDeckIds = [...trackStatuses]
    .filter(([, status]) => status.kind === 'fetching')
    .map(([deckId]) => deckId)
  const steps = discoverySteps({ networkState, devices, resolvedInterface, fetchingDeckIds })
  const numberConflicts = findNumberConflicts(devices)

  const automaticLabel =
    resolvedInterface.pinned || resolvedInterface.networkInterface === null
      ? 'Automatic'
      : `Automatic → ${resolvedInterface.networkInterface.name}`

  return (
    <>
      <section className="settings-section">
        <h3>Connection</h3>
        <ol className="discovery-steps" aria-label="Pro DJ Link connection progress">
          {steps.map((step) => (
            <li key={step.id} className={`discovery-step discovery-step-${step.state}`}>
              <span className="discovery-step-head">
                <span className="discovery-step-dot" aria-hidden="true" />
                <span className="discovery-step-label">{step.label}</span>
                <span className="sr-only">— {STEP_STATE_LABELS[step.state]}</span>
              </span>
              <span className="discovery-step-detail">{step.detail}</span>
            </li>
          ))}
        </ol>

        <ChoiceRow
          label="Network interface"
          hint="Adapter wired to the players. Automatic picks the one on the first player's subnet, which can land on the wrong adapter when several share it (169.254.x.x link-local)."
          value={prolinkInterface}
          options={[
            { value: NO_NETWORK_INTERFACE, label: automaticLabel },
            ...networkInterfaces.map((networkInterface) => ({
              value: networkInterface.name,
              label: `${networkInterface.name} (${networkInterface.ip})`
            }))
          ]}
          onChange={(value) => updateSetting('prolinkInterface', value)}
        />
      </section>

      <section className="settings-section">
        <h3>On the network{devices.length > 0 ? ` · ${devices.length}` : ''}</h3>

        {numberConflicts.map((conflict) => (
          <p key={conflict.deviceNumber} className="setting-hint setting-warning">
            {describeNumberConflict(conflict)}
          </p>
        ))}

        {devices.every(isVirtualDevice) ? (
          <SearchingState lastSeenAt={lastSeenAt} listening={networkState !== 'offline'} />
        ) : (
          <ul className="device-grid">
            {sortedDevices.map((device) => (
              <DeviceCard
                key={`${device.macAddress}@${device.ip}`}
                device={device}
                trackStatus={trackStatuses.get(device.deviceNumber)}
              />
            ))}
          </ul>
        )}
      </section>
    </>
  )
}

interface SearchingStateProps {
  lastSeenAt: number | null
  listening: boolean
}

function SearchingState({ lastSeenAt, listening }: SearchingStateProps): React.JSX.Element {
  const nowMs = useClockNow()
  return (
    <div className="device-searching" role="status">
      <div className={`device-radar${listening ? '' : ' device-radar-idle'}`} aria-hidden="true">
        <i />
        <i />
        <i />
        <em />
      </div>
      <p className="device-searching-title">
        {listening ? 'Listening for Pro DJ Link gear…' : 'Network engine stopped'}
      </p>
      {lastSeenAt !== null && (
        <p className="device-searching-sub">
          Last device seen {formatElapsed(nowMs - lastSeenAt)} ago
        </p>
      )}
      <ul className="device-searching-tips">
        <li>Plug this computer into the same switch or router as the players</li>
        <li>Several adapters on 169.254.x.x? Pick the one wired to the players above</li>
        <li>Check that the players are on and their Link cables are seated</li>
      </ul>
    </div>
  )
}

interface DeviceCardProps {
  device: DiscoveredDevice
  /** Set for physical players only. */
  trackStatus: PlayerTrackStatus | undefined
}

function DeviceCard({ device, trackStatus }: DeviceCardProps): React.JSX.Element {
  const isVirtual = isVirtualDevice(device)
  const conflict = device.numberHolders > 1
  const tone = conflict
    ? 'warn'
    : isVirtual
      ? 'virtual'
      : trackStatus?.kind === 'fetching'
        ? 'busy'
        : 'idle'

  return (
    <li className={`device-card device-card-${tone}`} title={`MAC ${device.macAddress}`}>
      <span className={`device-number device-number-${device.kind}`}>{device.deviceNumber}</span>
      <span className="device-card-body">
        <span className="device-card-name">
          <span className="device-card-title">{device.name}</span>
          <span className={`device-kind device-kind-${isVirtual ? 'virtual' : device.kind}`}>
            {isVirtual ? 'Virtual' : KIND_LABELS[device.kind]}
          </span>
          {conflict && (
            <span
              className="device-conflict-badge"
              title={`${device.numberHolders} devices announce number ${device.deviceNumber}`}
            >
              Number conflict
            </span>
          )}
        </span>
        <DeviceStatusLine device={device} isVirtual={isVirtual} trackStatus={trackStatus} />
        <span className="device-card-meta">
          {device.ip} · {device.peerCount} {device.peerCount === 1 ? 'peer' : 'peers'}
        </span>
      </span>
    </li>
  )
}

function DeviceStatusLine({
  device,
  isVirtual,
  trackStatus
}: {
  device: DiscoveredDevice
  isVirtual: boolean
  trackStatus: PlayerTrackStatus | undefined
}): React.JSX.Element {
  if (isVirtual) {
    return (
      <span className="device-card-status">
        This computer · {metadataRoute(device.deviceNumber)}
      </span>
    )
  }
  if (trackStatus === undefined) {
    return (
      <span className="device-card-status">
        {device.kind === 'mixer' ? 'Reports which channels are on air' : 'Pro DJ Link device'}
      </span>
    )
  }
  switch (trackStatus.kind) {
    case 'waiting':
      return (
        <span className="device-card-status">
          <span className="status-dot status-dot-pending" aria-hidden="true" />
          Waiting for its first status…
        </span>
      )
    case 'empty':
      return (
        <span className="device-card-status">
          <span className="status-dot status-dot-pending" aria-hidden="true" />
          No track loaded
        </span>
      )
    case 'fetching':
      return (
        <span className="device-card-status">
          <span className="status-dot status-dot-active" aria-hidden="true" />
          Fetching track info…
        </span>
      )
    case 'loaded':
      return (
        <span className="device-card-status device-card-track">
          <span className="status-dot status-dot-done" aria-hidden="true" />
          <span className="device-card-track-text">
            {trackStatus.artist === null
              ? trackStatus.title
              : `${trackStatus.title} — ${trackStatus.artist}`}
          </span>
        </span>
      )
  }
}
