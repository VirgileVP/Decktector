import { invoke, isTauri } from '@tauri-apps/api/core'
import { useEffect, useState } from 'react'

import { createRemoteScreen, randomScreenCode, remoteLink } from '../lib/remote-screens'
import type { RemoteScreen } from '../model'
import { ConfirmDialog } from './ConfirmDialog'
import { DraftInput } from './DraftInput'
import { RemoteQrCode } from './RemoteQrCode'

interface RemoteScreenRowProps {
  screen: RemoteScreen
  /** `http://host:port` of the running server; `null` while it is off. */
  origin: string | null
  onChange: (screen: RemoteScreen) => void
  onRemove: () => void
}

function RemoteScreenRow({
  screen,
  origin,
  onChange,
  onRemove
}: RemoteScreenRowProps): React.JSX.Element {
  const [qrShown, setQrShown] = useState(false)
  const [removing, setRemoving] = useState(false)
  const link = origin === null ? null : remoteLink(origin, screen.code)

  return (
    <li className="tempo-item">
      <div className="tempo-line">
        <DraftInput
          type="text"
          className="setting-text-input tempo-target-name"
          aria-label="Screen name"
          value={screen.name}
          onCommit={(name) => onChange({ ...screen, name: name.trim() || screen.name })}
        />
        <DraftInput
          type="text"
          className="setting-text-input remote-screen-code"
          aria-label={`${screen.name} code`}
          autoCapitalize="off"
          autoCorrect="off"
          spellCheck={false}
          value={screen.code}
          onCommit={(code) => onChange({ ...screen, code: code.trim() })}
        />
        <button
          type="button"
          className="setting-btn"
          title="Replace this code with a random one"
          onClick={() => onChange({ ...screen, code: randomScreenCode() })}
        >
          Random
        </button>
        <button
          type="button"
          className="setting-btn"
          aria-expanded={qrShown}
          disabled={link === null}
          onClick={() => setQrShown((shown) => !shown)}
        >
          QR
        </button>
        <button
          type="button"
          className="tempo-icon-btn"
          aria-label={`Delete ${screen.name}`}
          title="Delete screen"
          onClick={() => setRemoving(true)}
        >
          ×
        </button>
      </div>
      {link !== null && <p className="setting-hint setting-value-selectable">{link}</p>}
      {link !== null && qrShown && <RemoteQrCode url={link} />}
      {removing && (
        <ConfirmDialog
          title={`Delete ${screen.name}?`}
          confirmLabel="Delete screen"
          onConfirm={onRemove}
          onCancel={() => setRemoving(false)}
        >
          <p>Its link stops working at once and its display settings are lost.</p>
        </ConfirmDialog>
      )}
    </li>
  )
}

/** The screens with a code of their own, which keep their display settings from show to show. */
export function RemoteScreensEditor({ origin }: { origin: string | null }): React.JSX.Element {
  const [screens, setScreens] = useState<RemoteScreen[] | null>(null)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    if (!isTauri()) return
    invoke<RemoteScreen[]>('remote_screens')
      .then(setScreens)
      .catch((reason) => setError(String(reason)))
  }, [])

  /** Shown only once the app has accepted it: a refused code never looks saved. */
  const save = (next: RemoteScreen[]): void => {
    invoke('set_remote_screens', { screens: next })
      .then(() => {
        setScreens(next)
        setError(null)
      })
      .catch((reason) => setError(String(reason)))
  }

  return (
    <div className="tempo-card">
      <div className="tempo-card-head">
        <span className="setting-label">Named screens</span>
        <button
          type="button"
          className="setting-btn"
          disabled={screens === null}
          onClick={() =>
            screens && save([...screens, createRemoteScreen(crypto.randomUUID(), screens)])
          }
        >
          Add screen
        </button>
      </div>
      <p className="setting-hint">
        A fixed link for each computer that comes back, like the lighting desk&apos;s. Decktector
        keeps its display settings, whichever browser opens it. Changing a code disconnects the old
        link.
      </p>
      {error !== null && (
        <p className="setting-hint setting-error" role="alert">
          {error}
        </p>
      )}
      {screens !== null && screens.length > 0 && (
        <ul className="tempo-list">
          {screens.map((screen) => (
            <RemoteScreenRow
              key={screen.id}
              screen={screen}
              origin={origin}
              onChange={(changed) =>
                save(screens.map((other) => (other.id === changed.id ? changed : other)))
              }
              onRemove={() => save(screens.filter((other) => other.id !== screen.id))}
            />
          ))}
        </ul>
      )}
    </div>
  )
}
