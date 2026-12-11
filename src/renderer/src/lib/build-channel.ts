/**
 * Whether this build is anything other than a tagged release. CI sets
 * `VITE_RELEASE` to `'true'` only when it builds a `v*` tag, so branch
 * builds, local builds and `vite dev` all count as beta.
 */
export const IS_BETA_BUILD = import.meta.env.VITE_RELEASE !== 'true'
