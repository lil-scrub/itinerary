import { useEffect, useState, type FormEvent } from 'react'
import * as api from './api'
import { currencyName } from './currencies'

type Props = { user: api.User; onSaved: (user: api.User) => void; onDeleted: () => void }

export default function AccountPage({ user, onSaved, onDeleted }: Props) {
  const [countries, setCountries] = useState<(api.Country & { name: string })[]>()
  const [country, setCountry] = useState(user.home_country ?? '')
  const [transit, setTransit] = useState(user.show_transit)
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const [saved, setSaved] = useState(false)

  function load() {
    setError('')
    api.listCountries().then(
      (list) => {
        const names = new Intl.DisplayNames(undefined, { type: 'region' })
        setCountries(list.map((c) => ({ ...c, name: names.of(c.code) ?? c.code })).sort((a, b) => a.name.localeCompare(b.name)))
      },
      (e: Error) => setError(e.message),
    )
  }
  useEffect(load, [])

  async function submit(e: FormEvent) {
    e.preventDefault()
    setBusy(true)
    setError('')
    try {
      onSaved(await api.updateAccount({ home_country: country || null, show_transit: transit }))
      setSaved(true)
    } catch (err) {
      setError((err as Error).message)
    }
    setBusy(false)
  }

  async function remove() {
    if (!window.confirm("Delete your account? Trips you own are deleted for everyone on them. This can't be undone.")) return
    setError('')
    try {
      await api.deleteAccount()
      onDeleted()
    } catch (e) {
      setError((e as Error).message)
    }
  }

  const currency = countries?.find((c) => c.code === country)?.currency
  return (
    <main className="narrow" aria-busy={!countries && !error}>
      <h1>Your account</h1>
      <p className="account-user">{user.name} ({user.email})</p>
      {countries && (
        <form onSubmit={submit}>
          <label>
            Home country
            <select
              value={country}
              onChange={(e) => {
                setCountry(e.target.value)
                setSaved(false)
              }}
            >
              <option value="">Not set</option>
              {countries.map((c) => (
                <option key={c.code} value={c.code}>{c.name}</option>
              ))}
            </select>
            <small>
              {currency ? `Trips show you exchange rates in ${currencyName(currency)}.` : 'Sets the currency your trips show exchange rates in.'}
            </small>
          </label>
          <label className="check">
            <input
              type="checkbox"
              checked={transit}
              onChange={(e) => {
                setTransit(e.target.checked)
                setSaved(false)
              }}
            />
            Show public transport times between stops
          </label>
          {error && <p className="error" role="alert">{error}</p>}
          <div className="actions">
            <button className="button" disabled={busy}>{busy ? 'Saving…' : 'Save changes'}</button>
            <span role="status">{saved && 'Saved'}</span>
          </div>
        </form>
      )}
      {!countries && error && (
        <>
          <p className="error" role="alert">{error}</p>
          <button className="button" onClick={load}>Try again</button>
        </>
      )}
      <p className="danger">
        <button className="text-button" onClick={remove}>Delete your account</button>
      </p>
    </main>
  )
}
