import { useMemo } from 'react'

import { useDecktectorStore } from '../state/store'

/** Player numbers currently on the network, for the source pickers. */
export function useConnectedDeckIds(): ReadonlySet<number> {
  const devices = useDecktectorStore((s) => s.devices)
  return useMemo(() => new Set(devices.map((device) => device.deckId)), [devices])
}
