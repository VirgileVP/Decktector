import { describe, expect, it } from 'vitest'

import { createRemoteScreen, randomScreenCode, remoteLink } from './remote-screens'

describe('randomScreenCode', () => {
  it('draws 16 hex characters, different every time', () => {
    expect(randomScreenCode()).toMatch(/^[0-9a-f]{16}$/)
    expect(randomScreenCode()).not.toBe(randomScreenCode())
  })
})

describe('createRemoteScreen', () => {
  it('takes a name that is still free', () => {
    const second = { id: 'b', name: 'Screen 2', code: 'code-b' }
    expect(createRemoteScreen('a', []).name).toBe('Screen 1')
    expect(createRemoteScreen('c', [second]).name).toBe('Screen 3')
  })
})

describe('remoteLink', () => {
  it('carries the code, or nothing when there is none', () => {
    expect(remoteLink('http://10.0.0.2:7420', 'lights')).toBe('http://10.0.0.2:7420/?token=lights')
    expect(remoteLink('http://10.0.0.2:7420', null)).toBe('http://10.0.0.2:7420/')
  })
})
