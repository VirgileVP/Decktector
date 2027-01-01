import { describe, expect, it } from 'vitest'

import { parsePort } from './port'

describe('parsePort', () => {
  it('reads a port from 1 to 65535', () => {
    expect(parsePort('1')).toBe(1)
    expect(parsePort(' 30001 ')).toBe(30001)
    expect(parsePort('65535')).toBe(65535)
  })

  it('refuses anything else', () => {
    for (const text of ['', '0', '-1', '65536', '80.5', 'abc']) {
      expect(parsePort(text)).toBeNull()
    }
  })
})
