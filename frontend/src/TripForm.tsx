import { useEffect, useState, type FormEvent } from 'react'
import * as api from './api'
import { currencies, currencyName } from './currencies'
import { Link, navigate } from './router'

export function NewTrip({ user }: { user: api.User }) {
  return (
    <main className="narrow">
      <h1>Plan a trip</h1>
      <TripForm
        user={user}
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
          user={user}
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
  user: api.User
  submitLabel: string
  busyLabel: string
  cancelTo: string
  save: (input: api.TripInput) => Promise<void>
}

function TripForm({ trip, user, submitLabel, busyLabel, cancelTo, save }: Props) {
  const [start, setStart] = useState(trip?.start_date ?? '')
  const [end, setEnd] = useState(trip?.end_date ?? '')
  const [showRate, setShowRate] = useState(Boolean(trip?.local_currency))
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)

  async function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault()
    const data = new FormData(e.currentTarget)
    const local = showRate ? String(data.get('local_currency')) : null
    let home = showRate ? data.get('home_currency') as string | null : null
    if (local && !home) {
      // The trip still needs one for people who haven't set a country. Keep the one it has if it works.
      home = trip?.home_currency && trip.home_currency !== local ? trip.home_currency : user.home_currency
      if (home === local) {
        setError(`${currencyName(local)} is your home currency. Pick a different local currency.`)
        return
      }
    }
    setBusy(true)
    setError('')
    try {
      await save({
        name: String(data.get('name')),
        destination: String(data.get('destination')),
        start_date: start,
        end_date: end,
        local_currency: local,
        home_currency: home,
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
          {user.home_currency ? (
            <p><small>You'll see it in {currencyName(user.home_currency)}, from the home country in your account.</small></p>
          ) : (
            <CurrencySelect label="Home currency" name="home_currency" value={trip?.home_currency} hint="To skip this next time, set your home country in your account." />
          )}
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

function CurrencySelect({ label, name, value, hint }: { label: string; name: string; value?: string | null; hint?: string }) {
  return (
    <label>
      {label}
      <select name={name} required defaultValue={value ?? ''}>
        <option value="" disabled>Choose…</option>
        {currencies().map((c) => (
          <option key={c.code} value={c.code}>{c.name} ({c.code})</option>
        ))}
      </select>
      {hint && <small>{hint}</small>}
    </label>
  )
}
