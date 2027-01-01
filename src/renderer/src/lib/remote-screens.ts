import type { RemoteScreen } from '../model'

/** Same length as the guests' token the server draws. */
const RANDOM_CODE_BYTES = 8

/** A code nobody will guess, for a screen whose link is scanned or copied rather than typed. */
export function randomScreenCode(): string {
  return Array.from(crypto.getRandomValues(new Uint8Array(RANDOM_CODE_BYTES)), (byte) =>
    byte.toString(16).padStart(2, '0')
  ).join('')
}

/** A new screen under the first free "Screen N", with a random code to start with. */
export function createRemoteScreen(id: string, screens: readonly RemoteScreen[]): RemoteScreen {
  const names = new Set(screens.map((screen) => screen.name))
  let number = screens.length + 1
  while (names.has(`Screen ${number}`)) number += 1
  return { id, name: `Screen ${number}`, code: randomScreenCode() }
}

/** The link of whoever holds `token`; a plain address without one. */
export function remoteLink(origin: string, token: string | null): string {
  return token === null ? `${origin}/` : `${origin}/?token=${encodeURIComponent(token)}`
}
