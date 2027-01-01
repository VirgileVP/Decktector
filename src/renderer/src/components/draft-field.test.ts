import { describe, expect, it, vi } from 'vitest'

import { draftFieldProps } from './draft-field'

/** A field holding `value`, re-read after each event as a render would. */
function field(value: string) {
  let draft: string | null = null
  const onCommit = vi.fn()
  const props = () => draftFieldProps(draft, (next) => (draft = next), value, onCommit)
  return {
    onCommit,
    props,
    type: (text: string) => props().onChange({ target: { value: text } })
  }
}

describe('draftFieldProps', () => {
  it('shows what is typed without handing it up', () => {
    const host = field('127.0.0.1')
    for (const text of ['1', '192.168.1.2', '192.168.1.20']) host.type(text)
    expect(host.props().value).toBe('192.168.1.20')
    expect(host.onCommit).not.toHaveBeenCalled()
  })

  it('hands the text up once on blur, then shows the committed value again', () => {
    const host = field('127.0.0.1')
    host.type('192.168.1.20')
    host.props().onBlur()
    host.props().onBlur()
    expect(host.onCommit).toHaveBeenCalledExactlyOnceWith('192.168.1.20')
    expect(host.props().value).toBe('127.0.0.1')
  })

  it('hands the text up on Enter, and on no other key', () => {
    const port = field('8000')
    port.type('8001')
    port.props().onKeyDown({ key: '1' })
    expect(port.onCommit).not.toHaveBeenCalled()
    port.props().onKeyDown({ key: 'Enter' })
    expect(port.onCommit).toHaveBeenCalledExactlyOnceWith('8001')
  })

  it('hands nothing up for an untouched or unchanged field', () => {
    const port = field('8000')
    port.props().onBlur()
    port.type('8000')
    port.props().onBlur()
    expect(port.onCommit).not.toHaveBeenCalled()
  })
})
