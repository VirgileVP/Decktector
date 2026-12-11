import { describe, expect, it } from 'vitest'

import { moveDeck, nudgeDeck, orderDeckIds, sanitizeDeckOrder } from './deck-order'

describe('sanitizeDeckOrder', () => {
  it('keeps player numbers in their order', () => {
    expect(sanitizeDeckOrder([4, 5, 6, 1, 2, 3])).toEqual([4, 5, 6, 1, 2, 3])
  })

  it('drops repeats, keeping the first place', () => {
    expect(sanitizeDeckOrder([2, 1, 2])).toEqual([2, 1])
  })

  it('drops anything that is not a player number', () => {
    expect(sanitizeDeckOrder([0, 1, 7, 2.5, '3', null, 33, 4])).toEqual([1, 4])
  })

  it('treats non-arrays as no order', () => {
    expect(sanitizeDeckOrder(undefined)).toEqual([])
    expect(sanitizeDeckOrder({ 0: 1 })).toEqual([])
    expect(sanitizeDeckOrder('1,2')).toEqual([])
  })
})

describe('orderDeckIds', () => {
  it('sorts by number with no stored order', () => {
    expect(orderDeckIds([3, 1, 2], [])).toEqual([1, 2, 3])
  })

  it('follows the stored order', () => {
    expect(orderDeckIds([1, 2, 3, 4, 5, 6], [4, 5, 6, 1, 2, 3])).toEqual([4, 5, 6, 1, 2, 3])
  })

  it('skips ordered players that are not on the network', () => {
    expect(orderDeckIds([1, 3], [3, 2, 1])).toEqual([3, 1])
  })

  it('puts players missing from the order after it, by number', () => {
    expect(orderDeckIds([1, 2, 3, 4, 5], [3, 1])).toEqual([3, 1, 2, 4, 5])
  })
})

describe('moveDeck', () => {
  const visible = [1, 2, 3, 4]

  it('moves a deck later, shifting the ones in between back', () => {
    expect(moveDeck([], visible, 1, 3)).toEqual([2, 3, 1, 4])
  })

  it('moves a deck earlier, shifting the ones in between forward', () => {
    expect(moveDeck([], visible, 4, 2)).toEqual([1, 4, 2, 3])
  })

  it('swaps neighbours', () => {
    expect(moveDeck([], visible, 2, 3)).toEqual([1, 3, 2, 4])
  })

  it('returns the same order for a drop on itself or an unknown deck', () => {
    const order = [2, 1]
    expect(moveDeck(order, visible, 2, 2)).toBe(order)
    expect(moveDeck(order, visible, 2, 6)).toBe(order)
    expect(moveDeck(order, visible, 6, 2)).toBe(order)
  })

  it('keeps an absent player after the deck it followed', () => {
    // Player 5 is off the network; it sat between 2 and 3.
    expect(moveDeck([1, 2, 5, 3, 4], [1, 2, 3, 4], 4, 1)).toEqual([4, 1, 2, 5, 3])
  })

  it('keeps an absent player that led the order in front', () => {
    expect(moveDeck([6, 1, 2], [1, 2], 2, 1)).toEqual([6, 2, 1])
  })

  it('round-trips through orderDeckIds', () => {
    const order = moveDeck([1, 2, 5, 3, 4], [1, 2, 3, 4], 3, 1)
    expect(orderDeckIds([1, 2, 3, 4], order)).toEqual([3, 1, 2, 4])
    expect(orderDeckIds([1, 2, 3, 4, 5], order)).toEqual([3, 1, 2, 5, 4])
  })
})

describe('nudgeDeck', () => {
  const visible = [1, 2, 3]

  it('moves one place earlier or later', () => {
    expect(nudgeDeck([], visible, 2, -1)).toEqual([2, 1, 3])
    expect(nudgeDeck([], visible, 2, 1)).toEqual([1, 3, 2])
  })

  it('stops at either end', () => {
    const order = [1, 2, 3]
    expect(nudgeDeck(order, visible, 1, -1)).toBe(order)
    expect(nudgeDeck(order, visible, 3, 1)).toBe(order)
  })
})
