import { useEffect, useState } from 'react'
import * as api from './api'

/** Local development only: App leaves this out of production builds, and so does the server. */
export default function DevSwitcher({ current, onSwitch }: { current?: api.User; onSwitch: (user: api.User) => void }) {
  const [accounts, setAccounts] = useState<api.User[]>([])
  const [error, setError] = useState('')

  function load() {
    api.devAccounts().then(setAccounts, () => setError('Account switching is off. Start the server with mise run dev.'))
  }
  useEffect(load, [current?.id])

  function change(id: number) {
    setError('')
    api.devLogin(id).then(onSwitch, (e: Error) => setError(e.message))
  }

  return (
    <aside className="dev-switcher">
      <label>
        Local account
        <select value={current?.id ?? ''} onFocus={load} onChange={(e) => change(Number(e.target.value))}>
          <option value="" disabled>Logged out</option>
          {accounts.map((a) => <option key={a.id} value={a.id}>{a.name} ({a.email})</option>)}
        </select>
      </label>
      {error && <p role="alert">{error}</p>}
    </aside>
  )
}
