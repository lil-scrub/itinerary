import { useEffect, useState, type FormEvent } from 'react'
import * as api from './api'
import { currencies } from './currencies'
import { Link, navigate } from './router'

export function NewTrip() {
  return (
    <main className="narrow">
      <h1>Plan a trip</h1>
      <TripForm
        submitLabel="Create trip"
        busyLabel="Creating trip…"
        cancelTo="/trips"
        save={async (input) => {
          const trip = await api.createTrip(input)
          navigate(`/trips/${trip.id}`, { replace: true })
        }}
      />
    </main>
  )
}

export function EditTrip({ id, user }: { id: number; user: api.User }) {
  const [trip, setTrip] = useState<api.TripDetail>()
  const [error, setError] = useState('')
  useEffect(() => {
    api.getTrip(id).then(setTrip, (e: Error) => setError(e.message))
  }, [id])
  useEffect(() => {
    if (trip) document.title = `Edit ${trip.name} · Itinerary`
  }, [trip])

  async function remove() {
    if (!window.confirm(`Delete "${trip?.name}" and all its stops? This can't be undone.`)) return
    try {
      await api.deleteTrip(id)
      navigate('/trips', { replace: true })
    } catch (e) {
      setError((e as Error).message)
    }
  }

  async function leave() {
    const me = trip?.people.find((p) => p.user_id === user.id)
    if (!me || !window.confirm(`Leave "${trip?.name}"? You'll come off its stops and need a new invite to get back in.`)) return
    try {
      await api.removePerson(id, me.id)
      navigate('/trips', { replace: true })
    } catch (e) {
      setError((e as Error).message)
    }
  }

  return (
    <main className="narrow" aria-busy={!trip && !error}>
      <h1>Edit trip</h1>
      {trip && (
        <TripForm
          trip={trip}
          submitLabel="Save changes"
          busyLabel="Saving…"
          cancelTo={`/trips/${id}`}
          save={async (input) => {
            await api.updateTrip(id, input)
            navigate(`/trips/${id}`, { replace: true })
          }}
        />
      )}
      {error && <p className="error" role="alert">{error}</p>}
      {!trip && error && <Link className="button" href="/trips">Go to your trips</Link>}
      {trip?.role === 'member' && (
        <p className="danger">
          <button className="text-button" onClick={leave}>Leave this trip</button>
        </p>
      )}
      {trip?.role === 'owner' && (
        <p className="danger">
          <button className="text-button" onClick={remove}>Delete this trip</button>
        </p>
      )}
    </main>
  )
}

type Props = {
  trip?: api.Trip
  submitLabel: string
  busyLabel: string
  cancelTo: string
  save: (input: api.TripInput) => Promise<void>
}

function TripForm({ trip, submitLabel, busyLabel, cancelTo, save }: Props) {
  const [start, setStart] = useState(trip?.start_date ?? '')
  const [end, setEnd] = useState(trip?.end_date ?? '')
  const [showRate, setShowRate] = useState(Boolean(trip?.local_currency))
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)

  async function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault()
    const data = new FormData(e.currentTarget)
    setBusy(true)
    setError('')
    try {
      await save({
        name: String(data.get('name')),
        destination: String(data.get('destination')),
        start_date: start,
        end_date: end,
        local_currency: showRate ? String(data.get('local_currency')) : null,
        home_currency: showRate ? String(data.get('home_currency')) : null,
      })
    } catch (err) {
      setError((err as Error).message)
      setBusy(false)
    }
  }

  return (
    <form onSubmit={submit}>
      <label>
        Trip name
        <input name="name" required maxLength={100} defaultValue={trip?.name} />
      </label>
      <label>
        Destination
        <input name="destination" maxLength={100} defaultValue={trip?.destination} />
      </label>
      <div className="pair">
        <label>
          First day
          <input
            type="date"
            required
            value={start}
            onChange={(e) => {
              setStart(e.target.value)
              if (!end || end < e.target.value) setEnd(e.target.value)
            }}
          />
        </label>
        <label>
          Last day
          <input type="date" required min={start} value={end} onChange={(e) => setEnd(e.target.value)} />
        </label>
      </div>
      <label className="check">
        <input type="checkbox" checked={showRate} onChange={(e) => setShowRate(e.target.checked)} />
        Show an exchange rate
      </label>
      {showRate && (
        <>
          <CurrencySelect label="Local currency" name="local_currency" value={trip?.local_currency} />
          <CurrencySelect label="Home currency" name="home_currency" value={trip?.home_currency} />
        </>
      )}
      {error && <p className="error" role="alert">{error}</p>}
      <div className="actions">
        <button className="button" disabled={busy}>{busy ? busyLabel : submitLabel}</button>
        <Link href={cancelTo}>Cancel</Link>
      </div>
    </form>
  )
}

function CurrencySelect({ label, name, value }: { label: string; name: string; value?: string | null }) {
  return (
    <label>
      {label}
      <select name={name} required defaultValue={value ?? ''}>
        <option value="" disabled>Choose…</option>
        {currencies().map((c) => (
          <option key={c.code} value={c.code}>{c.name} ({c.code})</option>
        ))}
      </select>
    </label>
  )
}
