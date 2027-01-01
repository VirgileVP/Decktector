/**
 * The normalized domain model, as the renderer sees it.
 *
 * Every sibling module in this directory is generated from the Rust
 * definitions in `crates/decktector-core/src/model.rs` by `cargo test` —
 * do not edit them. This barrel is the one hand-written file here, so the UI
 * can import the whole model from a single path.
 */

export type { ActiveLoop } from './ActiveLoop'
export type { BeatGridBeat } from './BeatGridBeat'
export type { BpmRefresh } from './BpmRefresh'
export type { CueKind } from './CueKind'
export type { CustomValue } from './CustomValue'
export type { DeckState } from './DeckState'
export type { DeckTrack } from './DeckTrack'
export type { DeviceInfo } from './DeviceInfo'
export type { DeviceKind } from './DeviceKind'
export type { DiscoveredDevice } from './DiscoveredDevice'
export type { EngineSnapshot } from './EngineSnapshot'
export type { FrameRate } from './FrameRate'
export type { LinkOutputConfig } from './LinkOutputConfig'
export type { LinkOutputStatus } from './LinkOutputStatus'
export type { LoopRange } from './LoopRange'
export type { Ma2OutputConfig } from './Ma2OutputConfig'
export type { Ma2OutputStatus } from './Ma2OutputStatus'
export type { Ma2Resend } from './Ma2Resend'
export type { Ma2RouteStatus } from './Ma2RouteStatus'
export type { Ma2State } from './Ma2State'
export type { MessageIssue } from './MessageIssue'
export type { MessageKind } from './MessageKind'
export type { NetworkInterfaceInfo } from './NetworkInterfaceInfo'
export type { NetworkState } from './NetworkState'
export type { OscMessageConfig } from './OscMessageConfig'
export type { OscTarget } from './OscTarget'
export type { PlayState } from './PlayState'
export type { RemoteConfig } from './RemoteConfig'
export type { RemoteScreen } from './RemoteScreen'
export type { RemoteStatus } from './RemoteStatus'
export type { SpeedMasterRoute } from './SpeedMasterRoute'
export type { TargetIssue } from './TargetIssue'
export type { TempoOutputConfig } from './TempoOutputConfig'
export type { TempoOutputStatus } from './TempoOutputStatus'
export type { TempoSource } from './TempoSource'
export type { TimecodeConfig } from './TimecodeConfig'
export type { TimecodeProtocol } from './TimecodeProtocol'
export type { TimecodeStatus } from './TimecodeStatus'
export type { TrackCue } from './TrackCue'
export type { TrackEvent } from './TrackEvent'
export type { TrackEventKind } from './TrackEventKind'
export type { TrackInfo } from './TrackInfo'
export type { Trigger } from './Trigger'
export type { WaveformData } from './WaveformData'
export type { WaveformSegment } from './WaveformSegment'

/** Player number on the Pro DJ Link network (1-6). */
export type DeckId = number
