/** What a text input needs to hold a draft until it is committed. */
export function draftFieldProps(
  draft: string | null,
  setDraft: (draft: string | null) => void,
  value: string,
  onCommit: (value: string) => void
) {
  const commit = (): void => {
    if (draft !== null && draft !== value) onCommit(draft)
    setDraft(null)
  }
  return {
    value: draft ?? value,
    onChange: (event: { target: { value: string } }): void => setDraft(event.target.value),
    onBlur: commit,
    onKeyDown: (event: { key: string }): void => {
      if (event.key === 'Enter') commit()
    }
  }
}
