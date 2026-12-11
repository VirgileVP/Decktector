/**
 * The order the deck panels appear in the main window. By default players
 * line up by number; the operator can drag them into any other order — e.g.
 * two linked booths, one per row — and the order is kept in the settings.
 *
 * The stored order is a preference, not a list of what is on the network: it
 * may name players that are absent today and miss players that just showed
 * up. Absent ones are skipped, newcomers go after the ordered ones, by number.
 */

import type { DeckId } from '../model'
import { MAX_PLAYER_NUMBER } from './deck-labels'

/** Player numbers in the operator's chosen order; empty means "by number". */
export type DeckOrder = DeckId[]

function isPlayerNumber(value: unknown): value is DeckId {
  return (
    typeof value === 'number' && Number.isInteger(value) && value >= 1 && value <= MAX_PLAYER_NUMBER
  )
}

/**
 * Rebuilds an order from untrusted input (persisted storage, another window's
 * broadcast): unknown player numbers and repeats are dropped.
 */
export function sanitizeDeckOrder(raw: unknown): DeckOrder {
  if (!Array.isArray(raw)) return []
  const seen = new Set<DeckId>()
  for (const value of raw) {
    if (isPlayerNumber(value)) seen.add(value)
  }
  return [...seen]
}

/** `deckIds` laid out by `order`: ordered decks first, the rest after them by number. */
export function orderDeckIds(deckIds: readonly DeckId[], order: DeckOrder): DeckId[] {
  const present = new Set(deckIds)
  const ordered = order.filter((deckId) => present.has(deckId))
  const placed = new Set(ordered)
  const rest = deckIds.filter((deckId) => !placed.has(deckId)).sort((a, b) => a - b)
  return [...ordered, ...rest]
}

/**
 * The order after dropping `draggedId` where `targetId` is on screen: the
 * dragged deck takes the target's place and the decks in between shift by
 * one, as in any sortable list. `visible` is the order on screen now.
 *
 * Players in the stored order that are not on screen keep their relative
 * place, so a deck that drops off the network and comes back lands where the
 * operator left it rather than at the end.
 */
export function moveDeck(
  order: DeckOrder,
  visible: readonly DeckId[],
  draggedId: DeckId,
  targetId: DeckId
): DeckOrder {
  const from = visible.indexOf(draggedId)
  const to = visible.indexOf(targetId)
  if (from === -1 || to === -1 || from === to) return order

  const reordered = [...visible]
  reordered.splice(from, 1)
  reordered.splice(to, 0, draggedId)

  // Absent players stay in the stored order; re-insert each one after the
  // deck it followed before, so the visible ones' new order wins.
  const onScreen = new Set(visible)
  const result = [...reordered]
  let previous: DeckId | null = null
  for (const deckId of order) {
    if (onScreen.has(deckId)) {
      previous = deckId
      continue
    }
    const at = previous === null ? 0 : result.indexOf(previous) + 1
    result.splice(at, 0, deckId)
    previous = deckId
  }
  return result
}

/** The order after moving `deckId` one place earlier (`-1`) or later (`1`) on screen. */
export function nudgeDeck(
  order: DeckOrder,
  visible: readonly DeckId[],
  deckId: DeckId,
  step: -1 | 1
): DeckOrder {
  const target = visible[visible.indexOf(deckId) + step]
  return target === undefined ? order : moveDeck(order, visible, deckId, target)
}
