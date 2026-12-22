import type { Person, Stop } from './api'

/** "You, Ben and Theo", in the trip's order with you first. */
export function names(ids: number[], people: Person[], userId: number) {
  const list = people
    .filter((p) => ids.includes(p.id))
    .map((p) => (p.user_id === userId ? 'You' : p.name))
    .sort((a, b) => Number(b === 'You') - Number(a === 'You'))
  return list.length ? new Intl.ListFormat('en', { type: 'conjunction' }).format(list) : 'Nobody yet'
}

export type Lane = { key: string; people: number[]; stops: Stop[] }
export type Block = { kind: 'shared'; stops: Stop[] } | { kind: 'split'; lanes: Lane[] }

/**
 * Turns a day's stops, already in time order, into shared stretches and splits.
 * Between two shared stops, each distinct set of people gets its own lane.
 */
export function toBlocks(stops: Stop[]): Block[] {
  const blocks: Block[] = []
  for (const stop of stops) {
    let last = blocks.at(-1)
    if (stop.people === null) {
      if (last?.kind !== 'shared') blocks.push((last = { kind: 'shared', stops: [] }))
      last.stops.push(stop)
      continue
    }
    if (last?.kind !== 'split') blocks.push((last = { kind: 'split', lanes: [] }))
    const key = stop.people.join()
    let lane = last.lanes.find((l) => l.key === key)
    if (!lane) last.lanes.push((lane = { key, people: stop.people, stops: [] }))
    lane.stops.push(stop)
  }
  return blocks
}
