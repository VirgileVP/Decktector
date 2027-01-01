import { invoke, isTauri } from '@tauri-apps/api/core'
import { useEffect, useRef, useState } from 'react'

import { remoteLink } from '../lib/remote-screens'
import { THEMES } from '../lib/theme'
import { WAVEFORM_PLAYHEAD_POSITION_OPTIONS } from '../lib/waveform-playhead'
import type { NetworkInterfaceInfo } from '../model'
import { useRemoteStore } from '../state/remote'
import { useDownloadFolder } from '../state/download-folder'
import { useRemoteScreenStore } from '../state/remote-screen'
import {
  DECK_VIEW_PRESETS,
  matchingDeckViewPreset,
  NO_NETWORK_INTERFACE,
  REMOTE_MAX_CLIENTS_RANGE,
  TIMECODE_FRAME_RATE_OPTIONS,
  TIMECODE_PROTOCOL_OPTIONS,
  UI_SCALE_RANGE,
  WAVEFORM_OVERVIEW_HEIGHT_RANGE,
  WAVEFORM_SATURATION_RANGE,
  useSettings,
  type DeckViewPreset,
  type Settings
} from '../state/settings'
import { AboutSettings } from './AboutSettings'
import { CustomLogoSetting } from './CustomLogoSetting'
import { DECK_VIEW_TOGGLE_GROUPS } from './deck-view-toggle-rows'
import { DeckLabelsEditor } from './DeckLabelsEditor'
import { DevicesPanel } from './DevicesPanel'
import { DownloadFolderSetting } from './DownloadFolderSetting'
import { LineupEditor } from './LineupEditor'
import { RemoteLineupSettings } from './RemoteLineupSettings'
import { RemoteQrCode } from './RemoteQrCode'
import { RemoteScreensEditor } from './RemoteScreensEditor'
import { LinkOutputSection } from './LinkOutputSection'
import { Ma2OutputSection } from './Ma2OutputSection'
import { OnAirSourceSetting } from './OnAirSourceSetting'
import { ResetSettingsSetting } from './ResetSettingsSetting'
import { ChoiceRow, SliderRow, TextRow, ToggleRow } from './SettingControls'
import { TempoOutputSection } from './TempoOutputSection'
import { TrackDownloadSetting } from './TrackDownloadSetting'

const asPixels = (value: number): string => `${value} px`
const asPercent = (value: number): string => `${Math.round(value * 100)} %`

const SETTINGS_TABS = [
  'Interface',
  'Deck view',
  'Line up',
  'Timecode',
  'BPM output',
  'Remote view',
  'Devices',
  'About'
] as const
export type SettingsTab = (typeof SETTINGS_TABS)[number]

/** Tabs whose content needs more room than a settings list — the rail chief among them. */
const WIDE_TABS: readonly SettingsTab[] = ['Line up']

/** Tabs desktop-only gear needs — a remote browser has nothing to send timecode to,
 *  must not be able to control the very server that is showing it this screen, and
 *  must not see raw network identifiers (IP/MAC) for gear on a venue LAN that the
 *  remote link itself treats as untrusted. About opens its links through the shell,
 *  like the welcome notice it mirrors. */
const IS_TAURI = isTauri()
const SHELL_ONLY_TABS: readonly SettingsTab[] = [
  'Timecode',
  'BPM output',
  'Remote view',
  'Devices',
  'About'
]
const VISIBLE_SETTINGS_TABS = SETTINGS_TABS.filter(
  (tab) => IS_TAURI || !SHELL_ONLY_TABS.includes(tab)
)

interface SettingsDialogProps {
  onClose: () => void
  /** Tab to open on, e.g. jumping straight to Devices from the header's
   *  network-failed indicator. Defaults to the first tab. */
  initialTab?: SettingsTab
}

/** App settings, as a modal over the deck grid. Closes on Escape or backdrop click. */
export function SettingsDialog({
  onClose,
  initialTab = 'Interface'
}: SettingsDialogProps): React.JSX.Element {
  const panelRef = useRef<HTMLDivElement>(null)
  const settings = useSettings()
  const remoteStatus = useRemoteStore()
  const screenName = useRemoteScreenStore((s) => s.name)
  const [activeTab, setActiveTab] = useState<SettingsTab>(initialTab)
  const update = <K extends keyof Settings>(key: K) => {
    return (value: Settings[K]): void => settings.update(key, value)
  }
  // The download folder is kept by the desktop shell, not with the settings.
  const resetAllSettings = (): void => {
    settings.resetAll()
    if (IS_TAURI) void useDownloadFolder.getState().reset()
  }
  const activePreset = matchingDeckViewPreset(settings)

  const [networkInterfaces, setNetworkInterfaces] = useState<NetworkInterfaceInfo[]>([])
  const [midiPorts, setMidiPorts] = useState<string[]>([])
  const [ltcDevices, setLtcDevices] = useState<string[]>([])

  useEffect(() => {
    if (!isTauri()) return
    invoke<NetworkInterfaceInfo[]>('list_network_interfaces')
      .then(setNetworkInterfaces)
      .catch((error) => console.error('Failed to list network interfaces:', error))
  }, [])

  useEffect(() => {
    if (!isTauri()) return
    invoke<string[]>('list_midi_output_ports')
      .then(setMidiPorts)
      .catch((error) => console.error('Failed to list MIDI output ports:', error))
  }, [])

  useEffect(() => {
    if (!isTauri()) return
    invoke<string[]>('list_ltc_output_devices')
      .then(setLtcDevices)
      .catch((error) => console.error('Failed to list LTC output devices:', error))
  }, [])

  useEffect(() => {
    // The panel takes focus so Escape works without clicking inside first.
    // Mount-only: re-running this on every `onClose` identity change would
    // steal focus back from whatever field the user is typing into.
    panelRef.current?.focus()
  }, [])

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent): void => {
      if (event.key === 'Escape') onClose()
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [onClose])

  // The URL to hand out: the chosen interface's address once one is picked,
  // otherwise the first broadcastable adapter as a best-effort guess — the
  // server itself is bound to every interface in that case, so any of this
  // machine's addresses would work, not just the one shown here.
  const selectedInterface = networkInterfaces.find(
    (networkInterface) => networkInterface.name === settings.remoteInterface
  )
  const remoteHost = selectedInterface?.ip ?? networkInterfaces[0]?.ip ?? 'localhost'
  const scheme = remoteStatus.useTls ? 'https' : 'http'
  const remoteOrigin = remoteStatus.listening
    ? `${scheme}://${remoteHost}:${remoteStatus.port}`
    : null
  const remoteUrl = remoteOrigin && remoteLink(remoteOrigin, remoteStatus.token)

  const handleRegenerateToken = (): void => {
    if (!isTauri()) return
    invoke('regenerate_remote_token').catch((error) =>
      console.error('Failed to regenerate remote token:', error)
    )
  }

  return (
    <div className="settings-backdrop" onClick={onClose}>
      <div
        ref={panelRef}
        className={`settings-panel${WIDE_TABS.includes(activeTab) ? ' settings-panel-wide' : ''}`}
        role="dialog"
        aria-modal="true"
        aria-label="Settings"
        tabIndex={-1}
        onClick={(event) => event.stopPropagation()}
      >
        <header className="settings-head">
          <h2>Settings</h2>
          <button type="button" className="settings-close" title="Close" onClick={onClose}>
            ×
          </button>
        </header>

        <nav className="settings-tabs" role="tablist" aria-label="Settings sections">
          {VISIBLE_SETTINGS_TABS.map((tab) => (
            <button
              key={tab}
              type="button"
              role="tab"
              aria-selected={tab === activeTab}
              className={`settings-tab${tab === activeTab ? ' active' : ''}`}
              onClick={() => setActiveTab(tab)}
            >
              {tab}
            </button>
          ))}
        </nav>

        <div className="settings-tab-panel">
          {screenName !== null && (
            <p className="setting-hint screen-owner">
              These settings belong to the screen <strong>{screenName}</strong>. Decktector keeps
              them for next time.
            </p>
          )}
          {activeTab === 'Interface' && (
            <>
              <section className="settings-section">
                <h3>Theme</h3>
                <div className="theme-grid">
                  {THEMES.map((option) => (
                    <button
                      key={option.id}
                      type="button"
                      className={`theme-card${option.id === settings.theme ? ' active' : ''}`}
                      aria-pressed={option.id === settings.theme}
                      onClick={() => settings.update('theme', option.id)}
                    >
                      {/* Palettes are scoped by attribute, so a swatch can wear another
                        theme than the app and preview it without any extra CSS. */}
                      <span className="theme-swatch" data-theme={option.id}>
                        <i className="swatch-bg" />
                        <i className="swatch-panel" />
                        <i className="swatch-accent" />
                      </span>
                      <span className="theme-label">{option.label}</span>
                      <span className="theme-description">{option.description}</span>
                    </button>
                  ))}
                </div>
              </section>

              <section className="settings-section">
                <h3>Logo</h3>
                {IS_TAURI ? (
                  <CustomLogoSetting logo={settings.customLogo} onChange={update('customLogo')} />
                ) : (
                  <p className="setting-hint">
                    The logo follows the one set in the Decktector app.
                  </p>
                )}
              </section>

              <section className="settings-section">
                <h3>Display</h3>
                <SliderRow
                  label="Interface scale"
                  hint="Zooms the whole window — booth screens run from 13 to 27 inches"
                  value={settings.uiScale}
                  range={UI_SCALE_RANGE}
                  format={asPercent}
                  onChange={update('uiScale')}
                />
                <SliderRow
                  label="Detail waveform saturation"
                  hint="100 % shows the rekordbox color waveform as-is; 0 % is fully white, like a CDJ's White waveform display mode"
                  value={settings.waveformSaturation}
                  range={WAVEFORM_SATURATION_RANGE}
                  format={asPercent}
                  onChange={update('waveformSaturation')}
                />
                <ToggleRow
                  label="Mirrored detail waveform"
                  hint="Centers it symmetrically around its center line like on a CDJ"
                  checked={settings.waveformMirrored}
                  onChange={update('waveformMirrored')}
                />
                <ChoiceRow
                  label="Waveform playhead"
                  hint="Where the playhead sits on the detail waveform — on the left, most of the width shows what is coming up instead of what has already played"
                  value={settings.waveformPlayheadPosition}
                  options={WAVEFORM_PLAYHEAD_POSITION_OPTIONS}
                  onChange={update('waveformPlayheadPosition')}
                />
                <ToggleRow
                  label="Smooth waveform colors"
                  hint="Blends neighboring columns into a gradient instead of a hard-edged patchwork"
                  checked={settings.waveformSmoothing}
                  onChange={update('waveformSmoothing')}
                />
                <ToggleRow
                  label="Dim decks that are off air"
                  hint="Fades idle decks so the live ones read at a glance"
                  checked={settings.dimIdleDecks}
                  onChange={update('dimIdleDecks')}
                />
                <ToggleRow
                  label="Enlarge decks that are on air"
                  hint="In the stacked view, gives the live decks more of the height than the idle ones"
                  checked={settings.enlargeOnAirDeck}
                  onChange={update('enlargeOnAirDeck')}
                />
                <OnAirSourceSetting value={settings.onAirSource} onChange={update('onAirSource')} />
              </section>

              <section className="settings-section">
                <h3>Waveform overview</h3>
                <SliderRow
                  label="Overview height"
                  hint="Taller makes peaks and breaks easier to tell apart — never more than half of the deck's waveform area"
                  value={settings.waveformOverviewHeight}
                  range={WAVEFORM_OVERVIEW_HEIGHT_RANGE}
                  format={asPixels}
                  onChange={update('waveformOverviewHeight')}
                />
                <SliderRow
                  label="Overview saturation"
                  hint="0 % is the theme's single color; 100 % shows the same colors as the detail waveform"
                  value={settings.waveformOverviewSaturation}
                  range={WAVEFORM_SATURATION_RANGE}
                  format={asPercent}
                  onChange={update('waveformOverviewSaturation')}
                />
                <ToggleRow
                  label="Mirrored overview"
                  hint="Off, only the top half is drawn, twice as tall"
                  checked={settings.waveformOverviewMirrored}
                  onChange={update('waveformOverviewMirrored')}
                />
              </section>

              {IS_TAURI && (
                <section className="settings-section">
                  <h3>Window</h3>
                  <ToggleRow
                    label="Always on top"
                    hint="Keeps Decktector above every other application"
                    checked={settings.alwaysOnTop}
                    onChange={update('alwaysOnTop')}
                  />
                  <ToggleRow
                    label="Keep the screen awake"
                    hint="Holds off the screen saver while a set is running"
                    checked={settings.preventSleep}
                    onChange={update('preventSleep')}
                  />
                </section>
              )}

              {IS_TAURI && (
                <section className="settings-section">
                  <h3>Media & Downloads</h3>
                  <TrackDownloadSetting
                    value={settings.allowTrackDownload}
                    onChange={update('allowTrackDownload')}
                  />
                  <DownloadFolderSetting />
                </section>
              )}

              <section className="settings-section">
                <h3>Reset</h3>
                <ResetSettingsSetting onReset={resetAllSettings} />
              </section>
            </>
          )}

          {activeTab === 'Deck view' && (
            <>
              <section className="settings-section">
                <h3>Preset</h3>
                <div className="setting-row">
                  <span className="setting-text">
                    <span className="setting-label">What this deck view is for</span>
                    <span className="setting-hint">
                      A starting point for the toggles below — pick one, then fine-tune. A
                      popped-out deck window starts from these, then keeps its own.
                    </span>
                  </span>
                  <div className="setting-choice" role="group" aria-label="Deck view preset">
                    {(Object.keys(DECK_VIEW_PRESETS) as DeckViewPreset[]).map((preset) => (
                      <button
                        key={preset}
                        type="button"
                        title={DECK_VIEW_PRESETS[preset].hint}
                        className={activePreset === preset ? 'active' : ''}
                        aria-pressed={activePreset === preset}
                        onClick={() => settings.applyDeckViewPreset(preset)}
                      >
                        {DECK_VIEW_PRESETS[preset].label}
                      </button>
                    ))}
                  </div>
                </div>
              </section>

              {DECK_VIEW_TOGGLE_GROUPS.map((group) => (
                <section key={group.title} className="settings-section">
                  <h3>{group.title}</h3>
                  {group.rows.map((row) => (
                    <ToggleRow
                      key={row.key}
                      label={row.label}
                      hint={row.hint}
                      checked={settings[row.key]}
                      onChange={update(row.key)}
                    />
                  ))}
                </section>
              ))}

              <DeckLabelsEditor />
            </>
          )}

          {activeTab === 'Line up' && (IS_TAURI ? <LineupEditor /> : <RemoteLineupSettings />)}

          {IS_TAURI && activeTab === 'Timecode' && (
            <section className="settings-section">
              <h3>Timecode</h3>
              <p className="setting-hint setting-warning" role="note">
                Timecode output is still in development. Check it against your console before
                relying on it during a show, and expect behaviour to change in future releases.
              </p>
              <ChoiceRow
                label="Output"
                hint="Which deck to send from is picked in the header, or follows the on-air deck below"
                value={settings.timecodeProtocol}
                options={TIMECODE_PROTOCOL_OPTIONS}
                onChange={update('timecodeProtocol')}
              />
              <ToggleRow
                label="Follow the on-air deck"
                hint="Sends timecode from whichever deck is on air, as set by the on-air source in Interface. A manual pick in the header holds until another deck goes on air."
                checked={settings.timecodeFollowOnAir}
                onChange={update('timecodeFollowOnAir')}
              />
              <ChoiceRow
                label="Frame rate"
                hint="Must match the receiving lighting or video console"
                value={settings.timecodeFrameRate}
                options={TIMECODE_FRAME_RATE_OPTIONS}
                onChange={update('timecodeFrameRate')}
              />
              {settings.timecodeProtocol === 'artnet' && (
                <>
                  {networkInterfaces.length > 0 ? (
                    <ChoiceRow
                      label="Network interface"
                      hint="Adapter to broadcast Art-Net from — pick the one on the lighting network"
                      value={settings.timecodeArtNetInterface}
                      options={networkInterfaces.map((networkInterface) => ({
                        value: networkInterface.name,
                        label: `${networkInterface.name} (${networkInterface.ip})`
                      }))}
                      onChange={update('timecodeArtNetInterface')}
                    />
                  ) : (
                    <p className="setting-hint">
                      No network interface found — connect the lighting network and reopen settings.
                    </p>
                  )}
                  <TextRow
                    label="Art-Net port"
                    hint="6454 by convention — change only for a non-standard node"
                    type="number"
                    value={String(settings.timecodeArtNetPort)}
                    onChange={(value) => settings.update('timecodeArtNetPort', Number(value) || 0)}
                  />
                </>
              )}
              {settings.timecodeProtocol === 'mtc' &&
                (midiPorts.length > 0 ? (
                  <ChoiceRow
                    label="MIDI output"
                    hint="Port to send MTC quarter-frame messages to"
                    value={settings.timecodeMtcPort}
                    options={midiPorts.map((port) => ({ value: port, label: port }))}
                    onChange={update('timecodeMtcPort')}
                  />
                ) : (
                  <p className="setting-hint">
                    No MIDI output port found — Windows has no built-in virtual MIDI cable, install
                    loopMIDI (or similar) to create one, then reopen settings.
                  </p>
                ))}
              {settings.timecodeProtocol === 'ltc' &&
                (ltcDevices.length > 0 ? (
                  <ChoiceRow
                    label="Audio output"
                    hint="Device to send the LTC audio signal to — route it into the lighting or video console"
                    value={settings.timecodeLtcDevice}
                    options={ltcDevices.map((device) => ({ value: device, label: device }))}
                    onChange={update('timecodeLtcDevice')}
                  />
                ) : (
                  <p className="setting-hint">
                    No audio output device found — connect one and reopen settings.
                  </p>
                ))}
            </section>
          )}

          {IS_TAURI && activeTab === 'BPM output' && (
            <>
              <TempoOutputSection />
              <LinkOutputSection />
              <Ma2OutputSection />
            </>
          )}

          {IS_TAURI && activeTab === 'Remote view' && (
            <section className="settings-section">
              <h3>Remote view</h3>
              <ToggleRow
                label="Enable"
                hint="Serves a read-only copy of this screen to browsers on the local network"
                checked={settings.remoteEnabled}
                onChange={update('remoteEnabled')}
              />
              <ToggleRow
                label="Encrypt traffic (HTTPS / WSS)"
                hint="Secures HTTP and WebSocket streams with TLS. On local IP addresses, browsers will display a self-signed security prompt to accept on first visit."
                checked={settings.remoteUseTls}
                onChange={update('remoteUseTls')}
              />
              <ToggleRow
                label="Require access token"
                hint="Puts a random token in the guest link and QR code, renewed on every start. Named screens keep their own code. Off, the link is a plain address anyone on the network can open."
                checked={settings.remoteRequireToken}
                onChange={update('remoteRequireToken')}
              />
              {!settings.remoteRequireToken && (
                <p className="setting-hint setting-warning">
                  ⚠️ Without a token, any device that can reach this port sees the remote view. Use
                  it only on a private booth network.
                </p>
              )}
              <SliderRow
                label="Max connected devices"
                hint="Limits simultaneous viewers to avoid overloading the network on open festival Wi-Fi"
                value={settings.remoteMaxClients}
                range={REMOTE_MAX_CLIENTS_RANGE}
                format={(value) => `${value} device${value > 1 ? 's' : ''}`}
                onChange={update('remoteMaxClients')}
              />
              <TextRow
                label="Port"
                hint="Change only if this port is already used by something else"
                type="number"
                value={String(settings.remotePort)}
                onChange={(value) =>
                  settings.update('remotePort', Number(value) || settings.remotePort)
                }
              />
              <ChoiceRow
                label="Network interface"
                hint="Adapter to bind to. Picking a specific interface prevents exposing the remote view on public Wi-Fi."
                value={settings.remoteInterface}
                options={[
                  { value: NO_NETWORK_INTERFACE, label: 'Every interface' },
                  ...networkInterfaces.map((networkInterface) => ({
                    value: networkInterface.name,
                    label: `${networkInterface.name} (${networkInterface.ip})`
                  }))
                ]}
                onChange={update('remoteInterface')}
              />
              {settings.remoteInterface === NO_NETWORK_INTERFACE && (
                <p className="setting-hint setting-warning">
                  ⚠️ Binding to every interface exposes the server to all networks this computer is
                  on, including public venue Wi-Fi. In festival setups, select your booth adapter or
                  private hotspot.
                </p>
              )}
              {remoteStatus.error && (
                <p className="setting-hint">Could not start: {remoteStatus.error}</p>
              )}
              {remoteUrl && (
                <>
                  <p className="setting-hint">
                    Guest link — open it on another device on the same network:
                  </p>
                  <p className="setting-hint setting-value-selectable">{remoteUrl}</p>
                  <RemoteQrCode url={remoteUrl} />
                  {remoteStatus.useTls && (
                    <p className="setting-hint">
                      🔒 TLS Encrypted: Self-signed certificate. On first scan, tap &ldquo;Advanced
                      / Show Details&rdquo; in the mobile browser to accept and connect.
                    </p>
                  )}
                  <p className="setting-hint">
                    {remoteStatus.clientCount} / {settings.remoteMaxClients}{' '}
                    {remoteStatus.clientCount === 1 ? 'browser' : 'browsers'} connected
                  </p>
                  {remoteStatus.requireToken && (
                    <div style={{ marginTop: '8px' }}>
                      <button
                        type="button"
                        className="setting-btn"
                        onClick={handleRegenerateToken}
                        title="Generates a new random token and disconnects the browsers using the old one. Named screens stay."
                      >
                        ↻ Rotate link & disconnect guests
                      </button>
                    </div>
                  )}
                </>
              )}
              <RemoteScreensEditor origin={remoteOrigin} />
            </section>
          )}

          {IS_TAURI && activeTab === 'Devices' && (
            <DevicesPanel networkInterfaces={networkInterfaces} />
          )}

          {IS_TAURI && activeTab === 'About' && <AboutSettings />}
        </div>
      </div>
    </div>
  )
}
