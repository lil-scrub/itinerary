export type User = {
  id: number
  email: string
  name: string
  home_country: string | null
  /** Follows from the country. */
  home_currency: string | null
  /** Also see public transport times between stops. */
  show_transit: boolean
}
export type Country = { code: string; currency: string }

export type Trip = {
  id: number
  name: string
  destination: string
  start_date: string
  end_date: string
  /** Both are set when the trip shows an exchange rate, otherwise neither. */
  local_currency: string | null
  /** For people who haven't set a home country. */
  home_currency: string | null
  role: 'owner' | 'member'
  /** Only the owner gets this. Null means there's no working link. */
  invite_token: string | null
}
export type TripInput = Pick<Trip, 'name' | 'destination' | 'start_date' | 'end_date' | 'local_currency' | 'home_currency'>

/** One `base` buys `rate` of `quote`. */
export type Rate = { base: string; quote: string; rate: number; date: string }

export type Stop = {
  id: number
  day: string
  start_time: string | null
  duration_minutes: number | null
  title: string
  address: string
  notes: string
  link: string
  /** Set when the map service can supply the address, which we may show but not save. */
  place_id: string | null
  added_by_id: number | null
  added_by: string | null
  version: number
  /** Person IDs, or null when the whole group is going. */
  people: number[] | null
}
export type Person = { id: number; name: string; user_id: number | null }
export type StopInput = Pick<Stop, 'day' | 'start_time' | 'duration_minutes' | 'title' | 'address' | 'notes' | 'link' | 'place_id' | 'people'>
export type TripDetail = Trip & { people: Person[]; stops: Stop[] }

export type Invite = Pick<Trip, 'name' | 'destination' | 'start_date' | 'end_date'> & { owner: string }
export type InviteChoices = { joined_trip: number | null; unclaimed: Person[] }

import { apiFetch } from './platform'

/** Fired when the session has ended while someone was using the app. */
export const SIGNED_OUT = 'app:signed-out'

export class ApiError extends Error {
  constructor(
    readonly status: number,
    message: string,
  ) {
    super(message)
  }
}

async function request<T>(method: string, path: string, body?: unknown): Promise<T> {
  let res: Response
  try {
    res = await apiFetch(path, {
      method,
      headers: body === undefined ? undefined : { 'Content-Type': 'application/json' },
      body: body === undefined ? undefined : JSON.stringify(body),
    })
  } catch {
    throw new ApiError(0, "Can't reach the server. Check your connection and try again.")
  }
  if (!res.ok) {
    if (res.status === 401 && !path.startsWith('/auth/')) window.dispatchEvent(new Event(SIGNED_OUT))
    const data = await res.json().catch(() => null)
    throw new ApiError(res.status, data?.error ?? 'Something went wrong. Please try again.')
  }
  const text = await res.text()
  return (text ? JSON.parse(text) : undefined) as T
}

export const signup = (body: { name: string; email: string; password: string }) =>
  request<User>('POST', '/auth/signup', body)
export const login = (body: { email: string; password: string }) =>
  request<User>('POST', '/auth/login', body)
export const logout = () => request<void>('POST', '/auth/logout')
export const providers = () => request<{ google: boolean; apple: boolean }>('GET', '/auth/providers')
export const me = () => request<User>('GET', '/auth/me')

export const listCountries = () => request<Country[]>('GET', '/account/countries')
export const updateAccount = (body: Pick<User, 'home_country' | 'show_transit'>) => request<User>('PUT', '/account', body)
/** Also deletes the trips they own, for everyone on them. */
export const deleteAccount = () => request<void>('DELETE', '/account')

export const listTrips = () => request<Trip[]>('GET', '/trips')
export const createTrip = (body: TripInput) => request<Trip>('POST', '/trips', body)
export const getTrip = (id: number) => request<TripDetail>('GET', `/trips/${id}`)
export const updateTrip = (id: number, body: TripInput) => request<Trip>('PUT', `/trips/${id}`, body)
export const deleteTrip = (id: number) => request<void>('DELETE', `/trips/${id}`)

/** Null when the rate is turned off or can't be looked up right now. */
export const getRate = (trip: number) => request<Rate | null>('GET', `/trips/${trip}/rate`)

export const createStop = (trip: number, body: StopInput) => request<void>('POST', `/trips/${trip}/stops`, body)
export const updateStop = (trip: number, stop: number, body: StopInput & { version: number }) =>
  request<void>('PUT', `/trips/${trip}/stops/${stop}`, body)
export const deleteStop = (trip: number, stop: number) => request<void>('DELETE', `/trips/${trip}/stops/${stop}`)

/** Reads a place from a Google Maps link. The title or address is empty when the link doesn't have one. */
export const importPlace = (link: string) =>
  request<Pick<Stop, 'title' | 'address' | 'link' | 'place_id'>>('POST', '/places', { link })

/** Where to see it on the map service's own site, and the credit its terms ask for. */
export type MapLink = { url: string | null; credit: string | null }
export type PlaceAddress = MapLink & { address: string }
/** Null when the map service has no address for it. */
export const placeAddress = (trip: number, stop: number) =>
  request<PlaceAddress | { address: null }>('GET', `/trips/${trip}/stops/${stop}/address`).then((r) => (r.address === null ? null : (r as PlaceAddress)))

/** Minutes from one stop to another. Driving and transit are only looked up for walks of 15 minutes or more. */
export type Leg = MapLink & { walk: number | null; drive: number | null; transit: number | null }
export const travelTime = (trip: number, from: number, to: number) =>
  request<Leg>('GET', `/trips/${trip}/travel/${from}/${to}`)

export const addPerson = (trip: number, name: string) => request<void>('POST', `/trips/${trip}/people`, { name })
export const renamePerson = (trip: number, person: number, name: string) =>
  request<void>('PUT', `/trips/${trip}/people/${person}`, { name })
export const removePerson = (trip: number, person: number) => request<void>('DELETE', `/trips/${trip}/people/${person}`)

/** Someone else moved a stop this person is going to. The old values are what they last knew. */
export type Change = {
  id: number
  trip_id: number
  trip_name: string
  stop_id: number
  title: string
  old_day: string
  old_start_time: string | null
  day: string
  start_time: string | null
  changed_by: string | null
}
export const listChanges = () => request<Change[]>('GET', '/changes')
export const markChangesSeen = (ids: number[]) => request<void>('POST', '/changes/seen', { ids })

export const createInvite = (trip: number) => request<void>('POST', `/trips/${trip}/invite`)
export const cancelInvite = (trip: number) => request<void>('DELETE', `/trips/${trip}/invite`)
export const getInvite = (token: string) => request<Invite>('GET', `/invites/${token}`)
export const inviteChoices = (token: string) => request<InviteChoices>('GET', `/invites/${token}/people`)
export const joinTrip = (token: string, who: { traveler_id: number } | { name: string }) =>
  request<{ trip_id: number }>('POST', `/invites/${token}/join`, who)

// Local development only. These routes don't exist in production.
export const devAccounts = () => request<User[]>('GET', '/dev/accounts')
export const devLogin = (user_id: number) => request<User>('POST', '/dev/login', { user_id })
