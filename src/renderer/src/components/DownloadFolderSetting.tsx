import { useEffect, useState } from 'react'

import { useDownloadFolder } from '../state/download-folder'

/** Where downloaded tracks are saved: Downloads/Decktector until another folder is picked. */
export function DownloadFolderSetting(): React.JSX.Element {
  const { folder, error, load, choose, reset } = useDownloadFolder()
  const [busy, setBusy] = useState(false)

  useEffect(() => {
    void load()
  }, [load])

  const run = async (action: () => Promise<void>): Promise<void> => {
    setBusy(true)
    await action()
    setBusy(false)
  }

  return (
    <div className="setting-row">
      <span className="setting-text">
        <span className="setting-label">Download folder</span>
        <span className="setting-hint download-folder-path">{folder?.path}</span>
        {error !== null && (
          <span className="setting-hint setting-error" role="alert">
            {error}
          </span>
        )}
      </span>
      <span className="custom-logo-actions">
        {folder?.isDefault === false && (
          <button
            type="button"
            className="setting-btn"
            title="Save to Downloads/Decktector again"
            disabled={busy}
            onClick={() => void run(reset)}
          >
            Use default
          </button>
        )}
        <button
          type="button"
          className="setting-btn"
          disabled={busy}
          onClick={() => void run(choose)}
        >
          Choose folder…
        </button>
      </span>
    </div>
  )
}
