import { invoke, isTauri } from '@tauri-apps/api/core'
import { useEffect, useState } from 'react'

/** QR code of a remote view link, drawn by the app shell. */
export function RemoteQrCode({ url }: { url: string }): React.JSX.Element | null {
  const [drawn, setDrawn] = useState<{ url: string; svg: string } | null>(null)

  useEffect(() => {
    if (!isTauri()) return
    invoke<string>('remote_qr_svg', { url })
      .then((svg) => setDrawn({ url, svg }))
      .catch((error) => console.error('Failed to render the remote view QR code:', error))
  }, [url])

  // Never the code of another link while this one is being drawn.
  if (drawn?.url !== url) return null
  return (
    <img
      alt="QR code for the remote view URL"
      src={`data:image/svg+xml;utf8,${encodeURIComponent(drawn.svg)}`}
    />
  )
}
