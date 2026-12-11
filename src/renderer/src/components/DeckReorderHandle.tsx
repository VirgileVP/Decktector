import type { DeckId } from '../model'
import type { DeckReorderHandleProps } from './useDeckReorder'

/** Grip dots, two columns of three. */
const GRIP_DOTS = [
  [5, 3],
  [9, 3],
  [5, 7],
  [9, 7],
  [5, 11],
  [9, 11]
] as const

interface DeckReorderHandleComponentProps {
  deckId: DeckId
  handle: DeckReorderHandleProps
}

/**
 * Grip in a deck's corner: drag it onto another deck to move the deck to that
 * place (the decks in between shift by one), or focus it and use the arrow
 * keys. Shown on hover, like the pop-out button.
 */
export function DeckReorderHandle({
  deckId,
  handle
}: DeckReorderHandleComponentProps): React.JSX.Element {
  const title = `Drag to move deck ${deckId} (or use the arrow keys)`
  return (
    <button
      type="button"
      className="deck-reorder-handle"
      title={title}
      aria-label={title}
      {...handle}
    >
      <svg viewBox="0 0 14 14" width="14" height="14" aria-hidden="true">
        {GRIP_DOTS.map(([cx, cy]) => (
          <circle key={`${cx}-${cy}`} cx={cx} cy={cy} r="1.1" />
        ))}
      </svg>
    </button>
  )
}
