import { useState, type InputHTMLAttributes } from 'react'

import { draftFieldProps } from './draft-field'

type DraftInputProps = Omit<
  InputHTMLAttributes<HTMLInputElement>,
  'value' | 'onChange' | 'onBlur' | 'onKeyDown'
> & {
  value: string
  onCommit: (value: string) => void
}

/**
 * Input that hands its value up on Enter or when it loses focus, not on every
 * keystroke — for settings that send somewhere as soon as they change.
 */
export function DraftInput({ value, onCommit, ...input }: DraftInputProps): React.JSX.Element {
  const [draft, setDraft] = useState<string | null>(null)
  return <input {...input} {...draftFieldProps(draft, setDraft, value, onCommit)} />
}
