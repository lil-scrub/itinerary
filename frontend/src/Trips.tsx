import { useEffect, useState } from 'react'
import * as api from './api'
import { dateRange, today } from './dates'
import { Link } from './router'

export default function Trips({ user }: { user: api.User }) {
  const [trips, setTrips] = useState<api.Trip[]>()
  const [error, setError] = useState('')

  function load() {
    setError('')
    api.listTrips().then(setTrips, (e: Error) => setError(e.message))
  }
  useEffect(load, [])

  const now = today()
  const upcoming = trips?.filter((t) => t.end_date >= now) ?? []
  const past = (trips?.filter((t) => t.end_date < now) ?? []).reverse()

  return (
    <main className="page">
      <div className="page-head">
        <h1>Your trips</h1>
        {trips && trips.length > 0 && <Link className="button" href="/trips/new">Plan a trip</Link>}
      </div>
      {error && (
        <>
          <p className="error" role="alert">{error}</p>
          <button className="button" onClick={load}>Try again</button>
        </>
      )}
      {trips?.length === 0 && (
        <div className="empty">
          <p>No trips yet. Start with a name and dates, then fill in each day.</p>
          <Link className="button" href="/trips/new">Plan a trip</Link>
        </div>
      )}
      <TripList trips={upcoming} />
      {past.length > 0 && (
        <>
          <h2>Past trips</h2>
          <TripList trips={past} />
        </>
      )}
      <p className="signed-in">You're logged in as {user.name} ({user.email}).</p>
    </main>
  )
}

function TripList({ trips }: { trips: api.Trip[] }) {
  if (trips.length === 0) return null
  return (
    <ul className="trips">
      {trips.map((t) => (
        <li key={t.id}>
          <Link href={`/trips/${t.id}`}>
            <strong>{t.name}</strong>
            {t.destination && <span>{t.destination}</span>}
            <span className="dates">{dateRange(t.start_date, t.end_date)}</span>
          </Link>
        </li>
      ))}
    </ul>
  )
}
