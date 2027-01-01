import { useId } from 'react'

import { DraftInput } from './DraftInput'

interface ToggleRowProps {
  label: string
  hint: string
  checked: boolean
  onChange: (checked: boolean) => void
}

/** Labelled on/off switch, one per line. */
export function ToggleRow({ label, hint, checked, onChange }: ToggleRowProps): React.JSX.Element {
  return (
    <label className="setting-row">
      <span className="setting-text">
        <span className="setting-label">{label}</span>
        <span className="setting-hint">{hint}</span>
      </span>
      <input
        type="checkbox"
        className="setting-toggle"
        checked={checked}
        onChange={(event) => onChange(event.target.checked)}
      />
    </label>
  )
}

interface ChoiceRowProps<T extends string> {
  label: string
  hint: string
  value: T
  options: readonly { value: T; label: string }[]
  onChange: (value: T) => void
}

/** Segmented picker for a handful of named alternatives, one per line. */
export function ChoiceRow<T extends string>({
  label,
  hint,
  value,
  options,
  onChange
}: ChoiceRowProps<T>): React.JSX.Element {
  return (
    <div className="setting-row">
      <span className="setting-text">
        <span className="setting-label">{label}</span>
        <span className="setting-hint">{hint}</span>
      </span>
      <div className="setting-choice">
        {options.map((option) => (
          <button
            key={option.value}
            type="button"
            className={option.value === value ? 'active' : ''}
            aria-pressed={option.value === value}
            onClick={() => onChange(option.value)}
          >
            {option.label}
          </button>
        ))}
      </div>
    </div>
  )
}

interface TextRowProps {
  label: string
  hint: string
  value: string
  type?: 'text' | 'number'
  /** Caps what can be typed; only meaningful for `type="text"`. */
  maxLength?: number
  placeholder?: string
  onChange: (value: string) => void
  onBlur?: () => void
}

/** Single free-text or numeric field, one per line. */
export function TextRow({
  label,
  hint,
  value,
  type = 'text',
  maxLength,
  placeholder,
  onChange,
  onBlur
}: TextRowProps): React.JSX.Element {
  return (
    <label className="setting-row">
      <span className="setting-text">
        <span className="setting-label">{label}</span>
        <span className="setting-hint">{hint}</span>
      </span>
      <input
        type={type}
        className="setting-text-input"
        value={value}
        maxLength={maxLength}
        placeholder={placeholder}
        onChange={(event) => onChange(event.target.value)}
        onBlur={onBlur}
      />
    </label>
  )
}

interface DraftTextRowProps {
  label: string
  hint: string
  value: string
  type?: 'text' | 'number' | 'password'
  placeholder?: string
  /** Problem with the value, shown under the field. */
  error?: string | null
  onCommit: (value: string) => void
}

/**
 * Text field that hands its value up on Enter or when it loses focus, not on
 * every keystroke — for settings that open a connection when they change.
 */
export function DraftTextRow({
  label,
  hint,
  value,
  type = 'text',
  placeholder,
  error = null,
  onCommit
}: DraftTextRowProps): React.JSX.Element {
  const errorId = useId()

  return (
    <>
      <label className="setting-row">
        <span className="setting-text">
          <span className="setting-label">{label}</span>
          <span className="setting-hint">{hint}</span>
        </span>
        <DraftInput
          type={type}
          className="setting-text-input"
          value={value}
          placeholder={placeholder}
          autoComplete="off"
          autoCapitalize="off"
          spellCheck={false}
          aria-invalid={error !== null}
          aria-describedby={error === null ? undefined : errorId}
          onCommit={onCommit}
        />
      </label>
      {error !== null && (
        <p id={errorId} className="setting-hint setting-error" role="alert">
          {error}
        </p>
      )}
    </>
  )
}

interface SliderRowProps {
  label: string
  hint: string
  value: number
  range: { min: number; max: number; step: number }
  /** Rendered next to the label, e.g. "120 %". */
  format: (value: number) => string
  onChange: (value: number) => void
}

export function SliderRow({
  label,
  hint,
  value,
  range,
  format,
  onChange
}: SliderRowProps): React.JSX.Element {
  return (
    <label className="setting-row setting-row-slider">
      <span className="setting-text">
        <span className="setting-label">
          {label}
          <span className="setting-value">{format(value)}</span>
        </span>
        <span className="setting-hint">{hint}</span>
      </span>
      <input
        type="range"
        className="setting-slider"
        min={range.min}
        max={range.max}
        step={range.step}
        value={value}
        onChange={(event) => onChange(Number(event.target.value))}
      />
    </label>
  )
}
