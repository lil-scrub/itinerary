import { useEffect, useState, type FormEvent } from 'react'
import * as api from './api'
import InviteLink from './InviteLink'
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
    const joined = person.user_id !== null
    const effect = joined
      ? "They'll lose access and come off any stops they're on. The invite link will stop working too, so they can't rejoin with it."
      : "They'll be taken off any stops they're on."
    if (window.confirm(`Remove ${person.name} from this trip? ${effect}`)) {
      run(() => api.removePerson(id, person.id))
    }
  }

  return (
    <main className="narrow" aria-busy={!trip && !error}>
      <h1>Who's going</h1>
      <p>Add everyone on the trip, then pick who's going to each stop. They only need an account if they want to open the plan themselves.</p>
      {trip && (
        <ul className="people">
          {trip.people.map((p) => (
            <li key={p.id}>
              <PersonRow person={p} you={p.user_id === user.id} canRemove={p.user_id === null || trip.role === 'owner'} busy={busy} onRename={rename} onRemove={remove} />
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
      {trip?.role === 'owner' && <InviteLink trip={trip} busy={busy} run={run} />}
      <p><Link href={trip ? `/trips/${id}` : '/trips'}>{trip ? 'Back to the plan' : 'Go to your trips'}</Link></p>
    </main>
  )
}

type RowProps = {
  person: api.Person
  you: boolean
  canRemove: boolean
  busy: boolean
  onRename: (e: FormEvent<HTMLFormElement>, person: api.Person) => void
  onRemove: (person: api.Person) => void
}

function PersonRow({ person, you, canRemove, busy, onRename, onRemove }: RowProps) {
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
        canRemove && (
          <button type="button" className="text-button delete" disabled={busy} onClick={() => onRemove(person)} aria-label={`Remove ${person.name}`}>
            Remove
          </button>
        )
      )}
      {person.user_id !== null && !you && <small>Joined with their own account</small>}
    </form>
  )
}
