import { useState, type FormEvent } from 'react'
import * as api from './api'
import { longDay } from './dates'
import { endTime, formatDuration } from './schedule'

type Props = {
  tripId: number
  days: string[]
  day: string
  stop?: api.Stop
  people: api.Person[]
  userId: number
  /** Who a new stop starts out being for; null means everyone. */
  startWith?: number[] | null
  reload: () => Promise<unknown>
  onClose: () => void
}

export default function StopForm({ tripId, days, day, stop, people, userId, startWith = null, reload, onClose }: Props) {
  const [version, setVersion] = useState(stop?.version ?? 0)
  const everyone = people.map((p) => p.id)
  const [going, setGoing] = useState<number[]>((stop ? stop.people : startWith) ?? everyone)
  const allGoing = everyone.every((id) => going.includes(id))
  const [time, setTime] = useState(stop?.start_time ?? '')
  const length = stop?.duration_minutes ?? 0
  const [hours, setHours] = useState(length >= 60 ? String(Math.floor(length / 60)) : '')
  const [minutes, setMinutes] = useState(length % 60 ? String(length % 60) : '')
  const duration = Number(hours) * 60 + Number(minutes)
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)

  async function run(action: () => Promise<void>) {
    setBusy(true)
    setError('')
    try {
      await action()
    } catch (err) {
      setError((err as Error).message)
      if (err instanceof api.ApiError && err.status === 409) {
        // Someone else saved first. Saving again replaces their version on purpose.
        // Read it here without refreshing the page, which could move this form and lose the text.
        const latest = await api.getTrip(tripId).catch(() => null)
        const theirs = latest?.stops.find((s) => s.id === stop?.id)
        if (theirs) setVersion(theirs.version)
      }
      setBusy(false)
      return
    }
    // The change is saved, so close even if the reload fails.
    await reload().catch(() => {})
    onClose()
  }

  function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault()
    if (going.length === 0) {
      setError("Pick at least one person who's going.")
      return
    }
    const data = new FormData(e.currentTarget)
    const field = (name: string) => String(data.get(name) ?? '')
    const input: api.StopInput = {
      title: field('title'),
      day: field('day'),
      start_time: time || null,
      duration_minutes: duration || null,
      address: field('address'),
      link: field('link'),
      notes: field('notes'),
      people: allGoing ? null : going,
    }
    run(() => (stop ? api.updateStop(tripId, stop.id, { ...input, version }) : api.createStop(tripId, input)))
  }

  function remove() {
    if (stop && window.confirm(`Delete "${stop.title}"?`)) run(() => api.deleteStop(tripId, stop.id))
  }

  return (
    <form className="stop-form" onSubmit={submit} aria-label={stop ? `Edit ${stop.title}` : `Add a stop on ${longDay(day)}`}>
      <label>
        What's the stop?
        <input name="title" required maxLength={150} defaultValue={stop?.title} autoFocus />
      </label>
      <label>
        Day
        <select name="day" defaultValue={day}>
          {days.map((d) => <option key={d} value={d}>{longDay(d)}</option>)}
        </select>
      </label>
      <div className="pair">
        <label>
          Time (optional)
          <input type="time" value={time} onChange={(e) => setTime(e.target.value)} />
        </label>
        <fieldset aria-describedby="ends">
          <legend>How long? (optional)</legend>
          <div className="duration">
            <input type="number" inputMode="numeric" min={0} max={24} aria-label="Hours" value={hours} onChange={(e) => setHours(e.target.value)} />
            <span aria-hidden="true">h</span>
            <input type="number" inputMode="numeric" min={0} max={59} aria-label="Minutes" value={minutes} onChange={(e) => setMinutes(e.target.value)} />
            <span aria-hidden="true">min</span>
          </div>
        </fieldset>
      </div>
      <small id="ends" className="ends">
        {time && duration > 0 ? `Ends at ${endTime(time, duration)} (${formatDuration(duration)}).` : ''}
      </small>
      <label>
        Address (optional)
        <input name="address" maxLength={300} defaultValue={stop?.address} />
      </label>
      <label>
        Link (optional)
        <input name="link" inputMode="url" autoCapitalize="none" maxLength={1000} defaultValue={stop?.link} />
      </label>
      <label>
        Notes (optional)
        <textarea name="notes" rows={3} maxLength={2000} defaultValue={stop?.notes} />
      </label>
      {people.length > 1 && (
        <fieldset>
          <legend>Who's going?</legend>
          <div className="going">
            {people.map((p) => (
              <label key={p.id}>
                <input
                  type="checkbox"
                  checked={going.includes(p.id)}
                  onChange={(e) => setGoing(e.target.checked ? [...going, p.id] : going.filter((id) => id !== p.id))}
                />
                {p.user_id === userId ? 'You' : p.name}
              </label>
            ))}
          </div>
          <button type="button" className="text-button" onClick={() => setGoing(allGoing ? [] : everyone)}>
            {allGoing ? 'Clear all' : 'Select everyone'}
          </button>
        </fieldset>
      )}
      {error && <p className="error" role="alert">{error}</p>}
      <div className="actions">
        <button className="button" disabled={busy}>{busy ? 'Saving…' : stop ? 'Save changes' : 'Add stop'}</button>
        <button type="button" className="text-button" onClick={onClose}>Cancel</button>
        {stop && <button type="button" className="text-button delete" disabled={busy} onClick={remove}>Delete stop</button>}
      </div>
    </form>
  )
}
