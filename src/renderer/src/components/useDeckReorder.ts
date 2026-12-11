import { useEffect, useLayoutEffect, useRef, useState } from 'react'

import { moveDeck, nudgeDeck, orderDeckIds, type DeckOrder } from '../lib/deck-order'
import type { DeckId } from '../model'
import { useSettings } from '../state/settings'

/** Attribute every deck panel carries, so a drag can find the panels it moves. */
export const DECK_ID_ATTRIBUTE = 'data-deck-id'

/** Attribute on each reorder handle, so keyboard moves can give focus back to it. */
const HANDLE_ATTRIBUTE = 'data-deck-reorder'

/** How long the other decks take to slide out of the way, and the drop to settle. */
const SLIDE_MS = 200
const SLIDE_EASING = 'cubic-bezier(0.2, 0, 0, 1)'

/** Tags the animations this hook starts, so it never cancels anyone else's. */
const ANIMATION_ID = 'deck-reorder'

/** Lifts the dragged deck a little off the grid while it follows the pointer. */
const LIFT_SCALE = 1.02

/** Props a deck's reorder handle spreads onto its element. */
export interface DeckReorderHandleProps {
  [HANDLE_ATTRIBUTE]: DeckId
  onPointerDown: (event: React.PointerEvent<HTMLElement>) => void
  onPointerMove: (event: React.PointerEvent<HTMLElement>) => void
  onPointerUp: (event: React.PointerEvent<HTMLElement>) => void
  onPointerCancel: (event: React.PointerEvent<HTMLElement>) => void
  onLostPointerCapture: (event: React.PointerEvent<HTMLElement>) => void
  onKeyDown: (event: React.KeyboardEvent<HTMLElement>) => void
}

export interface DeckReorder {
  /** The deck being dragged, while a drag is on. */
  draggingId: DeckId | null
  handleProps: (deckId: DeckId) => DeckReorderHandleProps
}

/** One drag, from press to release. Kept out of React state: it changes on every pointer move. */
interface DragSession {
  pointerId: number
  deckId: DeckId
  /** The on-screen order when the drag started. */
  order: readonly DeckId[]
  /** Where each place in `order` sits on screen, measured before anything moved. */
  slots: DOMRect[]
  panels: Map<DeckId, HTMLElement>
  /** Screen pixels per CSS pixel inside the grid (the interface scale zooms it). */
  scale: number
  startX: number
  startY: number
  /** The place the dragged deck would take if dropped now. */
  targetIndex: number
  /** Dashed outline marking that place. */
  placeholder: HTMLElement
}

/** Positions to animate from once React has laid the decks out in their new order. */
interface PendingSettle {
  grid: Element
  first: Map<DeckId, DOMRect>
}

function prefersReducedMotion(): boolean {
  return window.matchMedia?.('(prefers-reduced-motion: reduce)').matches ?? false
}

/** The deck panels directly inside `grid`, by player number. */
function deckPanels(grid: Element): Map<DeckId, HTMLElement> {
  const panels = new Map<DeckId, HTMLElement>()
  for (const panel of grid.querySelectorAll<HTMLElement>(`:scope > [${DECK_ID_ATTRIBUTE}]`)) {
    panels.set(Number(panel.getAttribute(DECK_ID_ATTRIBUTE)), panel)
  }
  return panels
}

/** Screen pixels per CSS pixel for `panel`; 1 when it cannot be measured. */
function screenScale(panel: HTMLElement): number {
  const ratio = panel.getBoundingClientRect().width / panel.offsetWidth
  return Number.isFinite(ratio) && ratio > 0 ? ratio : 1
}

/** Stops this hook's animations on `panel` and drops its inline transform. */
function resetPanel(panel: HTMLElement): void {
  for (const animation of panel.getAnimations()) {
    if (animation.id === ANIMATION_ID) animation.cancel()
  }
  panel.style.transform = ''
}

/** Moves `panel` to an offset from its laid-out place, animated from where it is now. */
function slideTo(
  panel: HTMLElement,
  from: { x: number; y: number },
  to: { x: number; y: number }
): void {
  for (const animation of panel.getAnimations()) {
    if (animation.id === ANIMATION_ID) animation.cancel()
  }
  const animation = panel.animate(
    [
      { transform: `translate(${from.x}px, ${from.y}px)` },
      { transform: `translate(${to.x}px, ${to.y}px)` }
    ],
    { duration: prefersReducedMotion() ? 0 : SLIDE_MS, easing: SLIDE_EASING, fill: 'forwards' }
  )
  animation.id = ANIMATION_ID
}

/**
 * FLIP: with every panel back in its laid-out place, animate each one from
 * where it was on screen (`first`) to there, so nothing ever jumps.
 */
function settle({ grid, first }: PendingSettle): void {
  const panels = deckPanels(grid)
  panels.forEach(resetPanel)
  const reduced = prefersReducedMotion()
  for (const [deckId, panel] of panels) {
    const from = first.get(deckId)
    if (!from || reduced) continue
    const scale = screenScale(panel)
    const last = panel.getBoundingClientRect()
    const dx = (from.left - last.left) / scale
    const dy = (from.top - last.top) / scale
    if (Math.abs(dx) < 0.5 && Math.abs(dy) < 0.5) continue
    const animation = panel.animate(
      [{ transform: `translate(${dx}px, ${dy}px)` }, { transform: 'none' }],
      { duration: SLIDE_MS, easing: SLIDE_EASING }
    )
    animation.id = ANIMATION_ID
  }
}

function measure(grid: Element): Map<DeckId, DOMRect> {
  const rects = new Map<DeckId, DOMRect>()
  deckPanels(grid).forEach((panel, deckId) => rects.set(deckId, panel.getBoundingClientRect()))
  return rects
}

/** The place whose centre is closest to the pointer. */
function nearestSlot(slots: readonly DOMRect[], x: number, y: number): number {
  let best = 0
  let bestDistance = Infinity
  slots.forEach((slot, index) => {
    const distance = Math.hypot(slot.left + slot.width / 2 - x, slot.top + slot.height / 2 - y)
    if (distance < bestDistance) {
      best = index
      bestDistance = distance
    }
  })
  return best
}

function placePlaceholder(placeholder: HTMLElement, slot: DOMRect): void {
  placeholder.style.left = `${slot.left}px`
  placeholder.style.top = `${slot.top}px`
  placeholder.style.width = `${slot.width}px`
  placeholder.style.height = `${slot.height}px`
}

/** Slides every deck but the dragged one to where it would sit if dropped on `targetIndex`. */
function previewDrop(session: DragSession): void {
  const { order, slots, panels, deckId, scale, targetIndex } = session
  const preview = [...order]
  preview.splice(preview.indexOf(deckId), 1)
  preview.splice(targetIndex, 0, deckId)
  order.forEach((otherId, index) => {
    if (otherId === deckId) return
    const panel = panels.get(otherId)
    if (!panel) return
    const home = slots[index]
    const now = panel.getBoundingClientRect()
    const goal = slots[preview.indexOf(otherId)]
    slideTo(
      panel,
      { x: (now.left - home.left) / scale, y: (now.top - home.top) / scale },
      { x: (goal.left - home.left) / scale, y: (goal.top - home.top) / scale }
    )
  })
  placePlaceholder(session.placeholder, slots[targetIndex])
}

const EARLIER_KEYS = new Set(['ArrowUp', 'ArrowLeft'])
const LATER_KEYS = new Set(['ArrowDown', 'ArrowRight'])

/**
 * Drag-and-drop reordering of the deck panels, saved to the `deckOrder`
 * setting. The dragged deck follows the pointer, the others slide aside live
 * to show where it would land, and on release everything glides into its new
 * place. Built on pointer events rather than HTML5 drag and drop, which the
 * desktop webview hands to its own file-drop handling on some platforms, and
 * on direct style writes rather than React state, so a drag never re-renders
 * the decks' canvases. The handles also take the arrow keys, one place per
 * press.
 *
 * `visible` is the order the decks are on screen now.
 */
export function useDeckReorder(visible: readonly DeckId[]): DeckReorder {
  const [draggingId, setDraggingId] = useState<DeckId | null>(null)
  const sessionRef = useRef<DragSession | null>(null)
  const pendingRef = useRef<PendingSettle | null>(null)
  // Read at drop time; the latest render's order is the one the operator sees.
  const visibleRef = useRef(visible)

  // Runs before the browser paints the new order, so the decks animate from
  // where they were instead of flashing at their new place first.
  useLayoutEffect(() => {
    visibleRef.current = visible
    const pending = pendingRef.current
    if (pending) {
      pendingRef.current = null
      settle(pending)
    }
    // A player joining or leaving mid-drag reshuffles the grid under the
    // pointer: drop the drag rather than guess where the operator meant.
    const session = sessionRef.current
    if (session && session.order.join() !== visible.join()) endDrag(null)
    // `endDrag` only touches refs and state setters.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [visible])

  /** Writes `next` and animates the decks from their current spots into it. */
  const commit = (grid: Element, next: DeckOrder): void => {
    const { deckOrder, update } = useSettings.getState()
    const first = measure(grid)
    const changesScreen =
      next !== deckOrder &&
      visibleRef.current.join() !== orderDeckIds(visibleRef.current, next).join()
    if (next !== deckOrder) update('deckOrder', next)
    if (changesScreen) {
      pendingRef.current = { grid, first }
    } else {
      settle({ grid, first })
    }
  }

  /** Ends the drag: drops the deck on its target, or puts everything back with `null`. */
  function endDrag(targetId: DeckId | null): void {
    const session = sessionRef.current
    if (!session) return
    sessionRef.current = null
    session.placeholder.remove()
    setDraggingId(null)
    const grid = session.panels.get(session.deckId)?.parentElement
    if (!grid) return
    const next =
      targetId === null || targetId === session.deckId
        ? useSettings.getState().deckOrder
        : moveDeck(useSettings.getState().deckOrder, session.order, session.deckId, targetId)
    commit(grid, next)
  }

  // Escape abandons a drag where it is, as in any drag-and-drop.
  useEffect(() => {
    if (draggingId === null) return undefined
    const onKeyDown = (event: KeyboardEvent): void => {
      if (event.key !== 'Escape') return
      event.preventDefault()
      endDrag(null)
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [draggingId])

  // Never leave a stray outline behind if the grid unmounts mid-drag.
  useEffect(() => () => sessionRef.current?.placeholder.remove(), [])

  const handleProps = (deckId: DeckId): DeckReorderHandleProps => ({
    [HANDLE_ATTRIBUTE]: deckId,
    onPointerDown: (event) => {
      if (event.button !== 0 || sessionRef.current !== null) return
      const grid = event.currentTarget.closest(`[${DECK_ID_ATTRIBUTE}]`)?.parentElement
      if (!grid) return
      const order = [...visibleRef.current]
      const panels = deckPanels(grid)
      const dragged = panels.get(deckId)
      if (!dragged || order.some((id) => !panels.has(id))) return
      // Keeps the press from selecting text or starting a native drag.
      event.preventDefault()
      event.currentTarget.setPointerCapture(event.pointerId)
      // Measure the places from a still grid, not one caught mid-animation.
      panels.forEach(resetPanel)
      const placeholder = document.createElement('div')
      placeholder.className = 'deck-reorder-placeholder'
      document.body.append(placeholder)
      const session: DragSession = {
        pointerId: event.pointerId,
        deckId,
        order,
        slots: order.map((id) => panels.get(id)!.getBoundingClientRect()),
        panels,
        scale: screenScale(dragged),
        startX: event.clientX,
        startY: event.clientY,
        targetIndex: order.indexOf(deckId),
        placeholder
      }
      placePlaceholder(placeholder, session.slots[session.targetIndex])
      dragged.style.transform = `scale(${LIFT_SCALE})`
      sessionRef.current = session
      setDraggingId(deckId)
    },
    onPointerMove: (event) => {
      const session = sessionRef.current
      if (session?.pointerId !== event.pointerId) return
      const dx = (event.clientX - session.startX) / session.scale
      const dy = (event.clientY - session.startY) / session.scale
      const dragged = session.panels.get(session.deckId)
      if (dragged) dragged.style.transform = `translate(${dx}px, ${dy}px) scale(${LIFT_SCALE})`
      const targetIndex = nearestSlot(session.slots, event.clientX, event.clientY)
      if (targetIndex !== session.targetIndex) {
        session.targetIndex = targetIndex
        previewDrop(session)
      }
    },
    onPointerUp: (event) => {
      const session = sessionRef.current
      if (session?.pointerId !== event.pointerId) return
      endDrag(session.order[session.targetIndex])
    },
    onPointerCancel: (event) => {
      if (sessionRef.current?.pointerId === event.pointerId) endDrag(null)
    },
    onLostPointerCapture: (event) => {
      if (sessionRef.current?.pointerId === event.pointerId) endDrag(null)
    },
    onKeyDown: (event) => {
      const step = EARLIER_KEYS.has(event.key) ? -1 : LATER_KEYS.has(event.key) ? 1 : 0
      const grid = event.currentTarget.closest(`[${DECK_ID_ATTRIBUTE}]`)?.parentElement
      if (step === 0 || !grid || sessionRef.current !== null) return
      event.preventDefault()
      commit(grid, nudgeDeck(useSettings.getState().deckOrder, visibleRef.current, deckId, step))
      // Moving the panel moves its handle in the document, which can drop
      // focus; give it back so the next press keeps moving the same deck.
      requestAnimationFrame(() => {
        document.querySelector<HTMLElement>(`[${HANDLE_ATTRIBUTE}="${deckId}"]`)?.focus()
      })
    }
  })

  return { draggingId, handleProps }
}
