import type { Stop } from './api'

const toMinutes = (time: string) => Number(time.slice(0, 2)) * 60 + Number(time.slice(3, 5))

/** 95 → "1 h 35 min" */
export function formatDuration(minutes: number) {
  const h = Math.floor(minutes / 60)
  const m = minutes % 60
  return [h && `${h} h`, m && `${m} min`].filter(Boolean).join(' ')
}

/** "14:05", or "00:20 the next day" when it runs past midnight. */
export function endTime(start: string, duration: number) {
  const end = toMinutes(start) + duration
  const pad = (n: number) => String(n).padStart(2, '0')
  const clock = `${pad(Math.floor(end / 60) % 24)}:${pad(end % 60)}`
  return end >= 24 * 60 ? `${clock} the next day` : clock
}

const sharePeople = (a: Stop, b: Stop) =>
  a.people === null || b.people === null
    ? (a.people ?? b.people)?.length !== 0
    : a.people.some((p) => b.people!.includes(p))

/** For each stop, the later stops on the same day that start before it ends, for at least one person. */
export function findClashes(stops: Stop[]) {
  const clashes = new Map<number, Stop[]>()
  const timed = stops
    .filter((s) => s.start_time !== null)
    .sort((a, b) => toMinutes(a.start_time!) - toMinutes(b.start_time!))
  timed.forEach((a, i) => {
    const start = toMinutes(a.start_time!)
    const end = start + (a.duration_minutes ?? 0)
    const hit = timed.slice(i + 1).filter((b) => {
      const next = toMinutes(b.start_time!)
      return (next < end || (next === start && b.duration_minutes !== null)) && sharePeople(a, b)
    })
    if (hit.length) clashes.set(a.id, hit)
  })
  return clashes
}
