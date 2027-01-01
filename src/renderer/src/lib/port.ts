const MAX_PORT = 65535

/** Whether `value` is a port something can be sent to: an integer from 1 to 65535. */
export function isPort(value: unknown): value is number {
  return Number.isInteger(value) && Number(value) >= 1 && Number(value) <= MAX_PORT
}

/** The port typed in a field, or `null` when it is not one. */
export function parsePort(text: string): number | null {
  const port = Number(text)
  return isPort(port) ? port : null
}
