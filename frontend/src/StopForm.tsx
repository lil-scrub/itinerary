import { useState, type FormEvent } from 'react'
import * as api from './api'
import { longDay } from './dates'

type Props = {
  tripId: number
  days: string[]
  day: string
  stop?: api.Stop
  /** Reloads the trip and returns it. */
  reload: () => Promise<api.TripDetail>
  onClose: () => void
}

export default function StopForm({ tripId, days, day, stop, reload, onClose }: Props) {
  const [version, setVersion] = useState(stop?.version ?? 0)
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
        const latest = await reload().catch(() => null)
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
    const data = new FormData(e.currentTarget)
    const field = (name: string) => String(data.get(name) ?? '')
    const input: api.StopInput = {
      title: field('title'),
      day: field('day'),
      start_time: field('start_time') || null,
      address: field('address'),
      link: field('link'),
      notes: field('notes'),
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
      <div className="pair">
        <label>
          Day
          <select name="day" defaultValue={day}>
            {days.map((d) => <option key={d} value={d}>{longDay(d)}</option>)}
          </select>
        </label>
        <label>
          Time (optional)
          <input name="start_time" type="time" defaultValue={stop?.start_time ?? ''} />
        </label>
      </div>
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
      {error && <p className="error" role="alert">{error}</p>}
      <div className="actions">
        <button className="button" disabled={busy}>{busy ? 'Saving…' : stop ? 'Save changes' : 'Add stop'}</button>
        <button type="button" className="text-button" onClick={onClose}>Cancel</button>
        {stop && <button type="button" className="text-button delete" disabled={busy} onClick={remove}>Delete stop</button>}
      </div>
    </form>
  )
}
