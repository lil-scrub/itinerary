import { useCallback, useEffect, useState } from 'react'
import * as api from './api'
import { dateRange, daysBetween, longDay, shortDay, today } from './dates'
import { Link } from './router'
import StopForm from './StopForm'

type Open = { adding: string } | { editing: number } | null

export default function TripPage({ id, user }: { id: number; user: api.User }) {
  const [trip, setTrip] = useState<api.TripDetail>()
  const [error, setError] = useState('')
  const [open, setOpen] = useState<Open>(null)

  const reload = useCallback(async () => {
    try {
      const latest = await api.getTrip(id)
      setTrip(latest)
      setError('')
      return latest
    } catch (e) {
      setError((e as Error).message)
      throw e
    }
  }, [id])

  useEffect(() => {
    const load = () => void reload().catch(() => {})
    // Coming back to the tab picks up other people's changes.
    const onVisible = () => document.visibilityState === 'visible' && load()
    load()
    document.addEventListener('visibilitychange', onVisible)
    return () => document.removeEventListener('visibilitychange', onVisible)
  }, [reload])

  useEffect(() => {
    if (trip) document.title = `${trip.name} · Itinerary`
  }, [trip])

  if (!trip) {
    return (
      <main className="page" aria-busy={!error}>
        {error && (
          <>
            <h1>This trip didn't open</h1>
            <p role="alert">{error}</p>
            <Link className="button" href="/trips">Go to your trips</Link>
          </>
        )}
      </main>
    )
  }

  const days = daysBetween(trip.start_date, trip.end_date)
  const now = today()
  const close = () => setOpen(null)

  return (
    <main className="trip">
      <div className="trip-head">
        <Link href="/trips">Your trips</Link>
        <h1>{trip.name}</h1>
        <p>
          {trip.destination && <>{trip.destination}, </>}
          {dateRange(trip.start_date, trip.end_date)}
        </p>
        <Link href={`/trips/${id}/edit`}>Edit trip</Link>
      </div>

      {days.length > 1 && (
        <nav className="day-nav" aria-label="Days">
          {days.map((d) => (
            <a key={d} href={`#${d}`} aria-current={d === now ? 'date' : undefined}>
              {d === now ? 'Today' : shortDay(d)}
            </a>
          ))}
        </nav>
      )}

      {error && <p className="banner" role="alert">Couldn't get the latest changes. {error}</p>}

      <div className="days">
        {days.map((day, i) => {
          const stops = trip.stops.filter((s) => s.day === day)
          return (
            <section key={day} id={day} aria-labelledby={`h-${day}`}>
              <h2 id={`h-${day}`}>
                {longDay(day)} <span>{day === now ? 'Today' : `Day ${i + 1}`}</span>
              </h2>
              {stops.length > 0 && (
                <ol className="route">
                  {stops.map((s) =>
                    open && 'editing' in open && open.editing === s.id ? (
                      <li key={s.id} className="editing">
                        <StopForm tripId={id} days={days} day={day} stop={s} reload={reload} onClose={close} />
                      </li>
                    ) : (
                      <StopRow key={s.id} stop={s} mine={s.added_by_id === user.id} onEdit={() => setOpen({ editing: s.id })} />
                    ),
                  )}
                </ol>
              )}
              {open && 'adding' in open && open.adding === day ? (
                <StopForm tripId={id} days={days} day={day} reload={reload} onClose={close} />
              ) : (
                <button className="add" onClick={() => setOpen({ adding: day })} aria-label={`Add a stop on ${longDay(day)}`}>
                  Add a stop
                </button>
              )}
            </section>
          )
        })}
      </div>
    </main>
  )
}

function StopRow({ stop, mine, onEdit }: { stop: api.Stop; mine: boolean; onEdit: () => void }) {
  return (
    <li>
      {stop.start_time ? <time>{stop.start_time}</time> : <span className="any">Any time</span>}
      <div>
        <strong>{stop.title}</strong>
        {stop.address && (
          <a href={`https://www.google.com/maps/search/?api=1&query=${encodeURIComponent(stop.address)}`} target="_blank" rel="noreferrer">
            {stop.address}
          </a>
        )}
        {stop.notes && <span className="notes">{stop.notes}</span>}
        {stop.link && (
          <a href={stop.link} target="_blank" rel="noreferrer">{new URL(stop.link).hostname.replace(/^www\./, '')}</a>
        )}
        {!mine && stop.added_by && <span>Added by {stop.added_by}</span>}
      </div>
      <button className="text-button" onClick={onEdit} aria-label={`Edit ${stop.title}`}>Edit</button>
    </li>
  )
}
