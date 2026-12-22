import { useCallback, useEffect, useRef, useState } from 'react'
import * as api from './api'
import { shortDay } from './dates'
import { Link } from './router'

const REFRESH_MS = 5000
const TOAST_MS = 10_000

/** "18:00", with the day too when that's what changed. */
function when(day: string, time: string | null, withDay: boolean) {
  const clock = time ?? 'any time'
  return withDay ? `${shortDay(day)}, ${clock}` : clock
}

function describe(c: api.Change) {
  const moved = c.day !== c.old_day
  return `${c.changed_by ?? 'Someone'} changed ${c.title} from ${when(c.old_day, c.old_start_time, moved)} to ${when(c.day, c.start_time, moved)}.`
}

export const wasAt = (c: api.Change) => when(c.old_day, c.old_start_time, c.day !== c.old_day)

/** The newest change this browser has already popped up, so reloading doesn't repeat it. */
const toastedKey = (user: number) => `changes-toasted-${user}`

/** Other people's time changes that this person hasn't dismissed. */
export function useChanges(userId: number | null) {
  const [changes, setChanges] = useState<api.Change[]>([])
  const [toast, setToast] = useState<api.Change[]>([])
  /** Goes up when something is dismissed, so an answer already on its way can't bring it back. */
  const round = useRef(0)

  useEffect(() => {
    setChanges([])
    setToast([])
    if (userId === null) return
    let current = true
    const load = async () => {
      if (document.visibilityState !== 'visible') return
      const started = round.current
      // A failed check doesn't matter: the next one is seconds away.
      const latest = await api.listChanges().catch(() => null)
      if (!latest || !current || started !== round.current) return
      setChanges(latest)
      const key = toastedKey(userId)
      const fresh = latest.filter((c) => c.id > Number(localStorage.getItem(key)))
      if (fresh.length === 0) return
      localStorage.setItem(key, String(fresh.at(-1)!.id))
      setToast(fresh)
    }
    load()
    const timer = setInterval(load, REFRESH_MS)
    document.addEventListener('visibilitychange', load)
    return () => {
      current = false
      clearInterval(timer)
      document.removeEventListener('visibilitychange', load)
    }
  }, [userId])

  const closeToast = useCallback(() => setToast([]), [])

  const dismiss = useCallback(async (seen: api.Change[]) => {
    const ids = seen.map((c) => c.id)
    round.current++
    setChanges((all) => all.filter((c) => !ids.includes(c.id)))
    setToast([])
    // If this fails, the next check brings them back.
    await api.markChangesSeen(ids).catch(() => {})
    round.current++
  }, [])

  return { changes, toast, closeToast, dismiss }
}

type BannerProps = { changes: api.Change[]; onDismiss: (seen: api.Change[]) => void; /** Off on the trip's own page. */ linkTrips?: boolean }

export function ChangeBanner({ changes, onDismiss, linkTrips = false }: BannerProps) {
  if (changes.length === 0) return null
  return (
    <section className="changes" aria-label="Time changes">
      <ul>
        {changes.map((c) => (
          <li key={c.id}>
            {describe(c)}
            {linkTrips && <> <Link href={`/trips/${c.trip_id}`}>See {c.trip_name}</Link></>}
          </li>
        ))}
      </ul>
      <button className="text-button" onClick={() => onDismiss(changes)}>Got it</button>
    </section>
  )
}

export function ChangeToast({ changes, onClose }: { changes: api.Change[]; onClose: () => void }) {
  useEffect(() => {
    if (changes.length === 0) return
    const timer = setTimeout(onClose, TOAST_MS)
    return () => clearTimeout(timer)
  }, [changes, onClose])

  const [first] = changes
  const oneTrip = changes.every((c) => c.trip_id === first.trip_id)
  // The empty container stays on the page so screen readers announce what's put in it.
  return (
    <div className="toast-area" role="status">
      {first && (
        <div className="toast">
          <p>
            {changes.length === 1 ? describe(first) : `${changes.length} stops have new times.`}{' '}
            <Link href={oneTrip ? `/trips/${first.trip_id}` : '/trips'}>{oneTrip ? `See ${first.trip_name}` : 'See your trips'}</Link>
          </p>
          <button className="text-button" onClick={onClose}>Close</button>
        </div>
      )}
    </div>
  )
}
