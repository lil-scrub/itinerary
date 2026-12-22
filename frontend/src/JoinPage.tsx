import { useEffect, useState, type FormEvent } from 'react'
import * as api from './api'
import { dateRange } from './dates'
import { Link, navigate } from './router'

const PENDING = 'pending-invite'

/** The invite to return to after signing in. Kept per tab, so it survives the trip to Google. */
export function pendingInvite() {
  const path = sessionStorage.getItem(PENDING)
  return path?.startsWith('/join/') ? path : null
}

type Props = { token: string; user: api.User | null }

export default function JoinPage({ token, user }: Props) {
  const [invite, setInvite] = useState<api.Invite>()
  const [choices, setChoices] = useState<api.InviteChoices>()
  const [error, setError] = useState('')

  useEffect(() => {
    if (user) sessionStorage.removeItem(PENDING)
    api
      .getInvite(token)
      .then(async (found) => {
        setInvite(found)
        if (!user) {
          sessionStorage.setItem(PENDING, `/join/${token}`)
          return
        }
        const c = await api.inviteChoices(token)
        if (c.joined_trip) navigate(`/trips/${c.joined_trip}`, { replace: true })
        else setChoices(c)
      })
      .catch((e: Error) => {
        // A dead link shouldn't pull them back here after they sign in.
        sessionStorage.removeItem(PENDING)
        setError(e.message)
      })
  }, [token, user])

  useEffect(() => {
    if (invite) document.title = `Join ${invite.name} · Itinerary`
  }, [invite])

  if (!invite) {
    return (
      <main className="narrow" aria-busy={!error}>
        {error && (
          <>
            <h1>This invite didn't open</h1>
            <p role="alert">{error}</p>
            <Link className="button" href="/">Go to the home page</Link>
          </>
        )}
      </main>
    )
  }

  return (
    <main className="narrow">
      <h1>Join {invite.name}</h1>
      <p className="invite-details">
        {invite.owner} invited you.
        <br />
        {invite.destination && <>{invite.destination}, </>}
        {dateRange(invite.start_date, invite.end_date)}
      </p>
      {!user && (
        <>
          <p>To see the plan and add to it, create an account or log in.</p>
          <div className="actions">
            <Link className="button" href="/signup">Create an account</Link>
            <Link href="/login">Log in</Link>
          </div>
        </>
      )}
      {user && choices && <JoinForm token={token} user={user} choices={choices} />}
      {error && <p className="error" role="alert">{error}</p>}
    </main>
  )
}

function JoinForm({ token, user, choices }: { token: string; user: api.User; choices: api.InviteChoices }) {
  const [unclaimed, setUnclaimed] = useState(choices.unclaimed)
  const sameName = unclaimed.find((p) => p.name.toLowerCase() === user.name.toLowerCase())
  /** A person's ID, 'new', or nothing picked yet. */
  const [who, setWho] = useState<number | 'new' | null>(sameName?.id ?? (unclaimed.length ? null : 'new'))
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)

  async function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault()
    if (who === null) return
    const name = String(new FormData(e.currentTarget).get('name') ?? '')
    setBusy(true)
    setError('')
    try {
      const { trip_id } = await api.joinTrip(token, who === 'new' ? { name } : { traveler_id: who })
      navigate(`/trips/${trip_id}`, { replace: true })
    } catch (err) {
      setError((err as Error).message)
      setBusy(false)
      // Someone may have joined in the meantime, so refresh who's left.
      const latest = await api.inviteChoices(token).catch(() => null)
      if (!latest) return
      setUnclaimed(latest.unclaimed)
      if (who !== 'new' && !latest.unclaimed.some((p) => p.id === who)) setWho(null)
    }
  }

  return (
    <form onSubmit={submit}>
      {unclaimed.length > 0 && (
        <fieldset>
          <legend>Which one is you?</legend>
          <div className="choices">
            {unclaimed.map((p) => (
              <label key={p.id}>
                <input type="radio" name="who" required checked={who === p.id} onChange={() => setWho(p.id)} />
                {p.name}
              </label>
            ))}
            <label>
              <input type="radio" name="who" required checked={who === 'new'} onChange={() => setWho('new')} />
              I'm not on this list
            </label>
          </div>
        </fieldset>
      )}
      {who === 'new' && (
        <label>
          Your name on this trip
          <input name="name" required maxLength={60} defaultValue={user.name} />
        </label>
      )}
      {error && <p className="error" role="alert">{error}</p>}
      <button className="button" disabled={busy}>{busy ? 'Joining…' : 'Join trip'}</button>
      <small>You're logged in as {user.email}.</small>
    </form>
  )
}
