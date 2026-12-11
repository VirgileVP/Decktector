/// <reference types="vite/client" />

interface ImportMetaEnv {
  /**
   * Overrides the remote WebSocket port during `vite dev`, where the page
   * (Vite's dev server) and the remote server run on different ports. Unset
   * in a packaged build, where both are served from the same port.
   */
  readonly VITE_REMOTE_WS_PORT?: string
  /**
   * `'true'` only when CI builds a `v*` tag. Anything else (a branch build in
   * CI, a local build, `vite dev`) is a beta.
   */
  readonly VITE_RELEASE?: string
}
