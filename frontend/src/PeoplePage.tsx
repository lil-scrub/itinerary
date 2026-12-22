import { useEffect, useState, type FormEvent } from 'react'
import * as api from './api'
import { Link } from './router'

export default function PeoplePage({ id, user }: { id: number; user: api.User }) {
  const [trip, setTrip] = useState<api.TripDetail>()
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)

  useEffect(() => {
    api.getTrip(id).then(setTrip, (e: Error) => setError(e.message))
  }, [id])
  useEffect(() => {
    if (trip) document.title = `Who's going: ${trip.name} · Itinerary`
  }, [trip])

  async function run(action: () => Promise<void>) {
    setBusy(true)
    setError('')
    try {
      await action()
      setTrip(await api.getTrip(id))
      return true
    } catch (e) {
      setError((e as Error).message)
      return false
    } finally {
      setBusy(false)
    }
  }

  async function add(e: FormEvent<HTMLFormElement>) {
    e.preventDefault()
    const form = e.currentTarget
    const name = String(new FormData(form).get('name'))
    if (await run(() => api.addPerson(id, name))) form.reset()
  }

  function rename(e: FormEvent<HTMLFormElement>, person: api.Person) {
    e.preventDefault()
    run(() => api.renamePerson(id, person.id, String(new FormData(e.currentTarget).get('name'))))
  }

  function remove(person: api.Person) {
    if (window.confirm(`Remove ${person.name} from this trip? They'll be taken off any stops they're on.`)) {
      run(() => api.removePerson(id, person.id))
    }
  }

  return (
    <main className="narrow" aria-busy={!trip && !error}>
      <h1>Who's going</h1>
      <p>Add everyone on the trip, then pick who's going to each stop. They don't need an account.</p>
      {trip && (
        <ul className="people">
          {trip.people.map((p) => (
            <li key={p.id}>
              <PersonRow person={p} you={p.user_id === user.id} busy={busy} onRename={rename} onRemove={remove} />
            </li>
          ))}
        </ul>
      )}
      {error && <p className="error" role="alert">{error}</p>}
      {trip && (
        <form className="add-person" onSubmit={add}>
          <label>
            Add someone
            <input name="name" required maxLength={60} autoComplete="off" placeholder="Name" />
          </label>
          <button className="button" disabled={busy}>Add</button>
        </form>
      )}
      <p><Link href={trip ? `/trips/${id}` : '/trips'}>{trip ? 'Back to the plan' : 'Go to your trips'}</Link></p>
    </main>
  )
}

type RowProps = {
  person: api.Person
  you: boolean
  busy: boolean
  onRename: (e: FormEvent<HTMLFormElement>, person: api.Person) => void
  onRemove: (person: api.Person) => void
}

function PersonRow({ person, you, busy, onRename, onRemove }: RowProps) {
  const [name, setName] = useState(person.name)
  const changed = name.trim() !== '' && name.trim() !== person.name
  return (
    <form onSubmit={(e) => onRename(e, person)}>
      <input name="name" aria-label={`Name of ${person.name}`} required maxLength={60} value={name} onChange={(e) => setName(e.target.value)} />
      {changed ? (
        <button className="text-button" disabled={busy}>Save name</button>
      ) : you ? (
        <span>You</span>
      ) : (
        person.user_id === null && (
          <button type="button" className="text-button delete" disabled={busy} onClick={() => onRemove(person)} aria-label={`Remove ${person.name}`}>
            Remove
          </button>
        )
      )}
    </form>
  )
}
