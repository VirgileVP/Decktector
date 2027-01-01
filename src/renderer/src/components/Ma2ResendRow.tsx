import { useState } from 'react'

import { describeMa2Resend } from '../lib/ma2-output-config'
import type { Ma2Resend } from '../model'

interface Ma2ResendRowProps {
  resend: Ma2Resend
  /** Resolves to the BPM sent, or `null` if none was. */
  onResend: () => Promise<number | null>
}

/** Sends the master's last BPM to the console again, while the decks are idle. */
export function Ma2ResendRow({ resend, onResend }: Ma2ResendRowProps): React.JSX.Element {
  const [outcome, setOutcome] = useState('')
  const [sending, setSending] = useState(false)
  const ready = resend.type === 'ready'

  const send = async (): Promise<void> => {
    setSending(true)
    setOutcome('')
    const bpm = await onResend()
    setOutcome(bpm === null ? 'Not sent — try again' : `${bpm} BPM sent`)
    setSending(false)
  }

  return (
    <div className="setting-row ma2-resend">
      <span className="setting-text">
        <span className="setting-label">Last Master BPM</span>
        <span className="setting-hint">{describeMa2Resend(resend)}</span>
      </span>
      <span className="setting-hint" role="status">
        {ready ? outcome : ''}
      </span>
      <button
        type="button"
        className="setting-btn"
        disabled={!ready || sending}
        onClick={() => void send()}
      >
        Update BPM
      </button>
    </div>
  )
}
