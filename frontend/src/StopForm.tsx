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
  const [title, setTitle] = useState(stop?.title ?? '')
  const [address, setAddress] = useState(stop?.address ?? '')
  const [link, setLink] = useState(stop?.link ?? '')
  /** Google's ID for the place, and the link it came from. A different link means a different place. */
  const [place, setPlace] = useState({ id: stop?.google_place_id ?? null, link: stop?.link ?? '' })
  const placeId = link === place.link ? place.id : null
  const [mapsLink, setMapsLink] = useState('')
  const [importing, setImporting] = useState(false)
  const [imported, setImported] = useState<{ ok: boolean; message: string }>()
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

  async function importLink() {
    if (importing || !mapsLink.trim()) return
    setImporting(true)
    setImported(undefined)
    try {
      const found = await api.importPlace(mapsLink)
      // Replace all three, so nothing is left over from a link imported before.
      setTitle(found.title)
      setAddress(found.address)
      setLink(found.link)
      setPlace({ id: found.google_place_id, link: found.link })
      setMapsLink('')
      const message = !found.title
        ? 'This is a pin without a name, so give the stop a title.'
        : found.address || found.google_place_id
          ? `Filled in ${found.title}. Check the details, then add the stop.`
          : `Filled in ${found.title}. The link didn't include an address, so add one if you need it.`
      setImported({ ok: true, message })
    } catch (err) {
      setImported({ ok: false, message: (err as Error).message })
    }
    setImporting(false)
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
      google_place_id: placeId,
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
      {!stop && (
        <div>
          <div className="import">
            <label>
              Import from Google Maps
              <input
                inputMode="url"
                autoCapitalize="none"
                autoComplete="off"
                placeholder="Paste a link"
                value={mapsLink}
                onChange={(e) => setMapsLink(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key !== 'Enter') return
                  // Enter would otherwise submit the whole stop.
                  e.preventDefault()
                  importLink()
                }}
              />
            </label>
            <button type="button" className="button" disabled={importing || !mapsLink.trim()} onClick={importLink}>
              {importing ? 'Importing…' : 'Import'}
            </button>
          </div>
          <div role="status">
            {imported && <small className={imported.ok ? undefined : 'error'}>{imported.message}</small>}
          </div>
        </div>
      )}
      <label>
        What's the stop?
        <input name="title" required maxLength={150} value={title} onChange={(e) => setTitle(e.target.value)} autoFocus />
      </label>
      <label>
        Day
        <select name="day" defaultValue={day}>
          {days.map((d) => <option key={d} value={d}>{longDay(d)}</option>)}
        </select>
      </label>
      <div className="pair">
        <label>
          Time
          <input type="time" value={time} onChange={(e) => setTime(e.target.value)} />
        </label>
        <fieldset aria-describedby="ends">
          <legend>How long?</legend>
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
        Address
        <input name="address" maxLength={300} value={address} onChange={(e) => setAddress(e.target.value)} />
        {placeId && !address && <small>Leave this empty to show the address from Google Maps.</small>}
      </label>
      <label>
        Link
        <input name="link" inputMode="url" autoCapitalize="none" maxLength={1000} value={link} onChange={(e) => setLink(e.target.value)} />
      </label>
      <label>
        Notes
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
        <button className="button" disabled={busy || importing}>{busy ? 'Saving…' : stop ? 'Save changes' : 'Add stop'}</button>
        <button type="button" className="text-button" onClick={onClose}>Cancel</button>
        {stop && <button type="button" className="text-button delete" disabled={busy} onClick={remove}>Delete stop</button>}
      </div>
    </form>
  )
}
