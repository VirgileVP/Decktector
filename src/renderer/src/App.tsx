import { isTauri } from '@tauri-apps/api/core'
import { useEffect, useMemo, useState } from 'react'
import { useShallow } from 'zustand/react/shallow'

import neonLogo from './assets/neon-logo.png'
import { DeckPanel } from './components/DeckPanel'
import { DeckViewToggle } from './components/DeckViewToggle'
import { HeaderBlock } from './components/HeaderBlock'
import { RemoteLinkBanner } from './components/RemoteLinkBanner'
import { SettingsDialog, type SettingsTab } from './components/SettingsDialog'
import { UpdateNotice } from './components/UpdateNotice'
import { useAppShortcuts } from './components/useAppShortcuts'
import { useDeckReorder } from './components/useDeckReorder'
import { WelcomeDialog } from './components/WelcomeDialog'
import { IS_BETA_BUILD } from './lib/build-channel'
import { DECK_ACCENT_COLOR } from './lib/deck-colors'
import { orderDeckIds } from './lib/deck-order'
import { formatElapsed } from './lib/device-discovery'
import { loadDeckView, saveDeckView, type DeckView } from './lib/deck-view'
import { remoteFocusedDeck } from './lib/remote-url'
import { acknowledgeWelcomeNotice, loadShouldShowWelcomeNotice } from './lib/welcome-notice'
import { connectMainWindowCloseCascade } from './panels/close-panel-windows-on-exit'
import { restorePanelWindows } from './panels/restore-panel-windows'
import { connectDevicesToEngine, useDevicesStore } from './state/devices'
import { connectDownloadToEngine } from './state/download'
import { toggleFullscreen } from './state/fullscreen'
import { connectLineupBroadcast } from './state/lineup-broadcast'
import { connectLineupToRemote } from './state/lineup-remote'
import { connectLogoToRemote, useHeaderLogo } from './state/logo-remote'
import { connectPanelWindowRegistry } from './state/panel-windows'
import { connectRemoteToEngine } from './state/remote'
import { noteDeckViewChanged } from './state/remote-screen'
import { connectSettingsBroadcast } from './state/settings-broadcast'
import { useDeckViewToggles, useSettings } from './state/settings'
import { connectSettingsToApp } from './state/settings-sync'
import { connectStoreToEngine, useDecktectorStore } from './state/store'
import { connectTimecodeToEngine } from './state/timecode'
import { connectTimecodeFollowOnAir } from './state/timecode-follow'
import { connectUpdateCheck } from './state/update-check'
import { useClockNow } from './state/wall-clock'

/** The welcome notice opens links through the desktop shell, and a remote
 *  viewer is someone watching a set, not someone installing the app. */
const IS_TAURI = isTauri()

/** Evenly spaced teeth of the settings gear icon, in degrees. */
const GEAR_TOOTH_ANGLES = [0, 45, 90, 135, 180, 225, 270, 315] as const

const NETWORK_LABELS: Record<string, string> = {
  offline: 'Offline',
  searching: 'Searching for devices…',
  connected: 'Connected',
  failed: 'Connection failed'
}

/** Hover text for the header indicator, which opens the Devices tab. */
const NETWORK_TITLES: Record<string, string> = {
  offline: 'Network engine stopped — open Devices for details',
  searching: 'No Pro DJ Link gear found yet — open Devices to see what Decktector is listening for',
  connected: 'Open Devices to see the gear on the network',
  failed: 'Connection failed — open Devices to check what Decktector can see on the network'
}

function App(): React.JSX.Element {
  useEffect(() => connectStoreToEngine(), [])
  useEffect(() => connectSettingsToApp('main'), [])
  useEffect(() => connectSettingsBroadcast(), [])
  useEffect(() => connectLineupBroadcast(), [])
  useEffect(() => connectLineupToRemote(), [])
  useEffect(() => connectLogoToRemote(), [])
  useEffect(() => connectTimecodeToEngine(), [])
  useEffect(() => connectTimecodeFollowOnAir(), [])
  useEffect(() => connectDevicesToEngine(), [])
  useEffect(() => connectDownloadToEngine(), [])
  useEffect(() => connectRemoteToEngine(), [])
  useEffect(() => connectPanelWindowRegistry(), [])
  useEffect(() => connectMainWindowCloseCascade(), [])
  useEffect(() => connectUpdateCheck(), [])
  useEffect(() => {
    restorePanelWindows().catch((error: unknown) => {
      console.error('Failed to restore panel windows:', error)
    })
  }, [])

  const [focusedDeckId] = useState<number | null>(() => remoteFocusedDeck(window.location))
  const [view, setView] = useState<DeckView>(loadDeckView)
  const selectView = (next: DeckView): void => {
    setView(next)
    saveDeckView(next)
    noteDeckViewChanged()
  }

  const [settingsTab, setSettingsTab] = useState<SettingsTab | null>(null)
  const [welcomeOpen, setWelcomeOpen] = useState(() => IS_TAURI && loadShouldShowWelcomeNotice())
  const closeWelcome = (): void => {
    acknowledgeWelcomeNotice()
    setWelcomeOpen(false)
  }
  const deckViewToggles = useDeckViewToggles()
  const enlargeOnAirDeck = useSettings((s) => s.enlargeOnAirDeck)
  const headerLogo = useHeaderLogo()

  useAppShortcuts({
    toggleFullscreen,
    // Keeps whichever tab is already open rather than jumping back to the first.
    openSettings: () => setSettingsTab((tab) => tab ?? 'Interface')
  })

  const networkState = useDecktectorStore((s) => s.networkState)
  const lastDeviceSeenAt = useDevicesStore((s) => s.lastSeenAt)
  // Piggybacks on the app's one shared per-second tick so the "last seen"
  // label stays live without a second timer or an impure `Date.now()` read
  // in render.
  const nowMs = useClockNow()
  // `searching` after gear was seen means it all dropped off — say how long
  // ago rather than looking exactly like a fresh launch. Same length as the
  // plain searching label, so the header gutter budget still holds.
  const lostFor = lastDeviceSeenAt === null ? null : formatElapsed(nowMs - lastDeviceSeenAt)
  const gearLost = networkState === 'searching' && lostFor !== null
  const networkLabel =
    networkState === 'failed'
      ? `${NETWORK_LABELS.failed}${lostFor === null ? '' : ` — last seen ${lostFor} ago`}`
      : gearLost
        ? `Devices lost · ${lostFor} ago`
        : NETWORK_LABELS[networkState]
  const networkTitle = gearLost
    ? `Every device left the network ${lostFor} ago — open Devices to check the cabling and interface`
    : NETWORK_TITLES[networkState]
  const deckIds = useDecktectorStore(
    useShallow((s) =>
      Object.keys(s.decks)
        .map(Number)
        .sort((a, b) => a - b)
    )
  )
  // Full-screen focus (via `?deck=N`) forces the single-column layout
  // regardless of the view toggle — a multi-column grid would otherwise
  // leave the one visible deck sharing the screen with empty cells.
  const deckOrder = useSettings((s) => s.deckOrder)
  const orderedDeckIds = useMemo(() => orderDeckIds(deckIds, deckOrder), [deckIds, deckOrder])
  const visibleDeckIds =
    focusedDeckId !== null && deckIds.includes(focusedDeckId) ? [focusedDeckId] : orderedDeckIds
  const effectiveView: DeckView = focusedDeckId !== null ? 'stack' : view
  const reorder = useDeckReorder(visibleDeckIds)
  // Nothing to reorder with a single deck on screen.
  const canReorder = visibleDeckIds.length > 1

  return (
    <div className="app">
      <RemoteLinkBanner />
      <header className="app-header">
        <div className="header-left">
          {headerLogo === null && <img className="neon-logo" src={neonLogo} alt="NEON" />}
          {typeof headerLogo === 'string' && (
            <img className="custom-header-logo" src={headerLogo} alt="Logo" />
          )}
          {IS_BETA_BUILD && (
            <span className="beta-badge" title="Untagged build — not a release">
              BETA
            </span>
          )}
        </div>
        <HeaderBlock />
        <div className="header-right">
          {IS_TAURI ? (
            // The Devices tab is shell-only (see `SettingsDialog.tsx`), so this
            // shortcut only makes sense — and only renders as interactive — in
            // the desktop shell; a remote viewer gets a plain, inert indicator.
            <button
              type="button"
              className={`network-status network-${networkState} network-status-action`}
              title={networkTitle}
              onClick={() => setSettingsTab('Devices')}
            >
              <span className="network-dot" />
              {networkLabel}
            </button>
          ) : (
            <div className={`network-status network-${networkState}`}>
              <span className="network-dot" />
              {networkLabel}
            </div>
          )}
          <DeckViewToggle view={view} onSelect={selectView} />
          <button
            type="button"
            className="settings-button"
            title="Settings"
            aria-label="Settings"
            onClick={() => setSettingsTab('Interface')}
          >
            <svg viewBox="0 0 24 24" width="15" height="15" aria-hidden="true">
              {GEAR_TOOTH_ANGLES.map((angle) => (
                <rect
                  key={angle}
                  x="10.7"
                  y="1.4"
                  width="2.6"
                  height="6"
                  rx="1.1"
                  transform={`rotate(${angle} 12 12)`}
                />
              ))}
              {/* Hub with the center punched out by the even-odd rule. */}
              <path
                fillRule="evenodd"
                d="M12 5a7 7 0 1 0 0 14 7 7 0 1 0 0-14Zm0 4a3 3 0 1 1 0 6 3 3 0 0 1 0-6Z"
              />
            </svg>
          </button>
        </div>
      </header>

      {settingsTab !== null && (
        <SettingsDialog initialTab={settingsTab} onClose={() => setSettingsTab(null)} />
      )}

      {welcomeOpen && <WelcomeDialog onClose={closeWelcome} />}

      <UpdateNotice />

      <main
        className={`deck-grid view-${effectiveView}${enlargeOnAirDeck ? ' enlarge-on-air' : ''}${
          reorder.draggingId !== null ? ' deck-grid-dragging' : ''
        }`}
      >
        {visibleDeckIds.length === 0 ? (
          <div className="empty-state">
            <p>Waiting for Pro DJ Link devices…</p>
            <p className="empty-hint">
              Connect this machine to the same network as your CDJ/XDJ gear, and make sure Rekordbox
              is not running.
            </p>
          </div>
        ) : (
          visibleDeckIds.map((deckId) => (
            <DeckPanel
              key={deckId}
              deckId={deckId}
              accentColor={DECK_ACCENT_COLOR}
              view={deckViewToggles}
              reorder={
                canReorder
                  ? {
                      handle: reorder.handleProps(deckId),
                      dragging: reorder.draggingId === deckId
                    }
                  : undefined
              }
            />
          ))
        )}
      </main>
    </div>
  )
}

export default App
