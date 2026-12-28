import { Fragment, useCallback, useEffect, useRef, useState, type ReactNode } from 'react'
import * as api from './api'
import { ChangeBanner, wasAt } from './changes'
import ExchangeRate from './ExchangeRate'
import { dateRange, daysBetween, longDay, shortDay, today } from './dates'
import { names, toBlocks } from './people'
import { Link } from './router'
import { endTime, findClashes, formatDuration } from './schedule'
import StopForm from './StopForm'

/** How often to pick up other people's changes while the page is visible. */
const REFRESH_MS = 5000

type Open = { adding: string } | { editing: number } | null

type Props = {
  id: number
  user: api.User
  /** Time changes on this trip that the person hasn't dismissed. */
  changes: api.Change[]
  onDismiss: (seen: api.Change[]) => void
}

export default function TripPage({ id, user, changes, onDismiss }: Props) {
  const [trip, setTrip] = useState<api.TripDetail>()
  const [error, setError] = useState('')
  const [open, setOpen] = useState<Open>(null)
  /** Whose plan to show; null is the whole group. */
  const [person, setPerson] = useState<number | null>(null)

  /** Addresses from the map service by place ID, so each is only fetched (and paid for) once per visit. */
  const addresses = useRef(new Map<string, Promise<api.PlaceAddress | null>>())
  const findAddress = useCallback(
    (stop: number, place: string) => {
      let found = addresses.current.get(place)
      if (!found) {
        found = api.placeAddress(id, stop).catch(() => null)
        addresses.current.set(place, found)
      }
      return found
    },
    [id],
  )

  /** Travel times, kept for the visit for the same reason. Keyed by places, so editing an address looks it up again. */
  const legs = useRef(new Map<string, Promise<api.Leg | null>>())
  const findLeg = useCallback(
    (from: api.Stop, to: api.Stop) => {
      const key = JSON.stringify([place(from), place(to), user.show_transit])
      let found = legs.current.get(key)
      if (!found) {
        found = api.travelTime(id, from.id, to.id).catch(() => null)
        legs.current.set(key, found)
      }
      return found
    },
    [id, user.show_transit],
  )

  const formOpen = open !== null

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
    // Not while a form is open: if its stop were moved or deleted, the typed text would go with it.
    if (formOpen) return
    const load = () => {
      if (document.visibilityState === 'visible') reload().catch(() => {})
    }
    load()
    const timer = setInterval(load, REFRESH_MS)
    document.addEventListener('visibilitychange', load)
    return () => {
      clearInterval(timer)
      document.removeEventListener('visibilitychange', load)
    }
  }, [reload, formOpen])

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

  const { people } = trip
  const homeCurrency = user.home_currency ?? trip.home_currency
  const days = daysBetween(trip.start_date, trip.end_date)
  const now = today()
  const close = () => setOpen(null)
  // Someone else may have removed the person being viewed.
  const viewing = people.find((p) => p.id === person)
  const isGroup = people.length > 1
  const formProps = { tripId: id, days, people, userId: user.id, reload, onClose: close }

  const isEditing = (s: api.Stop) => open !== null && 'editing' in open && open.editing === s.id
  const row = (s: api.Stop, clashes: Clashes, who?: string) => (
    <StopRow key={s.id} stop={s} who={who} clashes={clashes.get(s.id)} change={changes.find((c) => c.stop_id === s.id)} mine={s.added_by_id === user.id} onEdit={() => setOpen({ editing: s.id })} findAddress={findAddress} />
  )
  const rowOrForm = (s: api.Stop, clashes: Clashes, who?: string) =>
    isEditing(s) ? (
      <li key={s.id} className="editing">
        <StopForm {...formProps} day={s.day} stop={s} />
      </li>
    ) : (
      row(s, clashes, who)
    )

  /** Rows with the travel time between each pair of stops that both have a place, starting from `from` if given. */
  const withLegs = (stops: api.Stop[], render: (s: api.Stop) => ReactNode, from?: api.Stop) =>
    stops.map((s, i) => {
      const prev = i ? stops[i - 1] : from
      const travel = !!prev && !!place(prev) && place(s) && place(prev) !== place(s)
      return (
        <Fragment key={s.id}>
          {travel && <TravelLeg key={`${place(prev)}→${place(s)}`} from={prev} to={s} findLeg={findLeg} />}
          {render(s)}
        </Fragment>
      )
    })

  /** One person's day: their own stops with the shared ones merged in. */
  function personDay(stops: api.Stop[], me: api.Person) {
    const mine = stops.filter((s) => s.people === null || s.people.includes(me.id))
    if (mine.length === 0) return null
    const clashes = findClashes(mine)
    return (
      <ol className="route">
        {withLegs(mine, (s) => {
          const others = s.people?.filter((p) => p !== me.id)
          if (!others) return rowOrForm(s, clashes, 'Everyone')
          return rowOrForm(s, clashes, others.length ? `With ${names(others, people, user.id).replace(/^You/, 'you')}` : 'Solo')
        })}
      </ol>
    )
  }

  /** The whole group's day: one line that branches when people do different things. */
  function groupDay(stops: api.Stop[]) {
    const clashes = findClashes(stops)
    /** Where everyone was before splitting up, so each lane starts with how to get from there. */
    let together: api.Stop | undefined
    return toBlocks(stops).map((block) => {
      if (block.kind === 'shared') {
        together = block.stops.at(-1)
        return (
          <ol className="route" key={`shared-${block.stops[0].id}`}>
            {withLegs(block.stops, (s) => rowOrForm(s, clashes, isGroup ? 'Everyone' : undefined))}
          </ol>
        )
      }
      const editing = block.lanes.flatMap((l) => l.stops).find(isEditing)
      const free = people.filter((p) => !block.lanes.some((l) => l.people.includes(p.id))).map((p) => p.id)
      return (
        <div className="split" key={`split-${block.lanes[0].stops[0].id}`}>
          {/* Lanes are too narrow for the form, so it opens above them. */}
          {editing && <StopForm key={editing.id} {...formProps} day={editing.day} stop={editing} />}
          <div className="lanes">
            {block.lanes.map((lane) => (
              <section key={lane.key} className="lane">
                <h3>{names(lane.people, people, user.id)}</h3>
                <ol className="route">{withLegs(lane.stops, (s) => row(s, clashes), together)}</ol>
              </section>
            ))}
          </div>
          {free.length > 0 && <p className="free">Nothing planned: {names(free, people, user.id)}</p>}
        </div>
      )
    })
  }

  return (
    <main className="trip">
      <div className="trip-head">
        <h1>{trip.name}</h1>
        <p>
          {trip.destination && <>{trip.destination}, </>}
          {dateRange(trip.start_date, trip.end_date)}
        </p>
        {trip.local_currency && homeCurrency !== trip.local_currency && (
          <ExchangeRate key={`${trip.local_currency}-${homeCurrency}`} trip={id} />
        )}
        <div className="actions">
          <Link href={`/trips/${id}/people`}>{isGroup ? `Who's going (${people.length})` : 'Add or invite people'}</Link>
          <Link href={`/trips/${id}/edit`}>Edit trip</Link>
        </div>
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

      <ChangeBanner changes={changes} onDismiss={onDismiss} />

      <div className="days">
        {isGroup && (
          <div className="viewing" role="group" aria-label="Whose plan to show">
            <button aria-pressed={!viewing} onClick={() => setPerson(null)}>Whole group</button>
            {people.map((p) => (
              <button key={p.id} aria-pressed={viewing?.id === p.id} onClick={() => setPerson(p.id)}>
                {p.user_id === user.id ? 'You' : p.name}
              </button>
            ))}
          </div>
        )}
        {days.map((day, i) => {
          const stops = trip.stops.filter((s) => s.day === day)
          return (
            <section key={day} id={day} aria-labelledby={`h-${day}`}>
              <h2 id={`h-${day}`}>
                {longDay(day)} <span>{day === now ? 'Today' : `Day ${i + 1}`}</span>
              </h2>
              {viewing ? personDay(stops, viewing) : groupDay(stops)}
              {open && 'adding' in open && open.adding === day ? (
                <StopForm {...formProps} day={day} startWith={viewing ? [viewing.id] : null} />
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

/** What the map service can route to: the typed address, or else the imported place. */
const place = (s: api.Stop) => s.address || s.place_id

type FindAddress = (stop: number, place: string) => Promise<api.PlaceAddress | null>
type FindLeg = (from: api.Stop, to: api.Stop) => Promise<api.Leg | null>
type Clashes = Map<number, api.Stop[]>
type RowProps = { stop: api.Stop; who?: string; clashes?: api.Stop[]; change?: api.Change; mine: boolean; onEdit: () => void; findAddress: FindAddress }

function StopRow({ stop, who, clashes, change, mine, onEdit, findAddress }: RowProps) {
  const length = stop.duration_minutes
  return (
    <li>
      {stop.start_time ? <time>{stop.start_time}</time> : <span className="any">Any time</span>}
      <div>
        <strong>
          {stop.title}
          {change && <> <span className="changed" role="img" aria-label={`Time changed, was ${wasAt(change)}`} title={`Was ${wasAt(change)}`}>!</span></>}
        </strong>
        {length !== null && (
          <span className="length">
            {stop.start_time ? `Until ${endTime(stop.start_time, length)} (${formatDuration(length)})` : formatDuration(length)}
          </span>
        )}
        {clashes && (
          <span className="clash">Overlaps with {clashes.map((c) => `${c.title} at ${c.start_time}`).join(', ')}</span>
        )}
        {who && <span className="who">{who}</span>}
        {stop.address && (
          <a href={`https://www.google.com/maps/search/?api=1&query=${encodeURIComponent(stop.address)}`} target="_blank" rel="noreferrer">
            {stop.address}
          </a>
        )}
        {!stop.address && stop.place_id && (
          <MapAddress key={stop.place_id} stop={stop} place={stop.place_id} findAddress={findAddress} />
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

function MapAddress({ stop, place, findAddress }: { stop: api.Stop; place: string; findAddress: FindAddress }) {
  const [address, setAddress] = useState<api.PlaceAddress | null>(null)
  useEffect(() => {
    let current = true
    findAddress(stop.id, place).then((found) => current && setAddress(found))
    return () => {
      current = false
    }
  }, [stop.id, place, findAddress])

  if (!address) return null
  return (
    <span className="map-address">
      <MapLinkText link={address}>{address.address}</MapLinkText>
      {address.credit && <span className="map-credit" translate="no">{address.credit}</span>}
    </span>
  )
}

/** Links to the map service's own site when it gave us somewhere to link to. */
function MapLinkText({ link, children }: { link: api.MapLink; children: ReactNode }) {
  return link.url ? <a href={link.url} target="_blank" rel="noreferrer">{children}</a> : <span>{children}</span>
}

/** Walking time for short hops, otherwise driving and, if they've asked for it, public transport. */
function TravelLeg({ from, to, findLeg }: { from: api.Stop; to: api.Stop; findLeg: FindLeg }) {
  const [leg, setLeg] = useState<api.Leg | null>(null)
  const ref = useRef<HTMLLIElement>(null)
  useEffect(() => {
    let current = true
    // Each lookup is billed, so only for legs someone scrolls near.
    const seen = new IntersectionObserver(
      ([entry]) => {
        if (!entry.isIntersecting) return
        seen.disconnect()
        findLeg(from, to).then((found) => current && setLeg(found))
      },
      { rootMargin: '400px' },
    )
    seen.observe(ref.current!)
    return () => {
      current = false
      seen.disconnect()
    }
  }, [from, to, findLeg])

  const walking = leg?.drive === null
  const times = !leg
    ? []
    : walking
      ? [leg.walk !== null && `${formatDuration(leg.walk)} walk`]
      : [`${formatDuration(leg.drive!)} by car`, leg.transit !== null && `${formatDuration(leg.transit)} by public transport`]
  const shown = times.filter((t): t is string => !!t)
  return (
    <li className="leg" ref={ref}>
      {leg && shown.length > 0 && (
        <>
          <MapLinkText link={leg}>{shown.map((t) => <span key={t}>{t}</span>)}</MapLinkText>
          {leg.credit && <span className="map-credit" translate="no">{leg.credit}</span>}
        </>
      )}
    </li>
  )
}
