import { useState, type FormEvent } from 'react'
import * as api from './api'
import { Link } from './router'

type Props = { mode: 'login' | 'signup'; onDone: (user: api.User) => void }

export default function AuthPage({ mode, onDone }: Props) {
  const isSignup = mode === 'signup'
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)

  async function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault()
    const data = new FormData(e.currentTarget)
    const field = (name: string) => String(data.get(name) ?? '')
    const credentials = { email: field('email'), password: field('password') }
    setBusy(true)
    setError('')
    try {
      onDone(await (isSignup ? api.signup({ name: field('name'), ...credentials }) : api.login(credentials)))
    } catch (err) {
      setError((err as Error).message)
      setBusy(false)
    }
  }

  return (
    <main className="narrow">
      <h1>{isSignup ? 'Create an account' : 'Log in'}</h1>
      <form onSubmit={submit}>
        {isSignup && (
          <label>
            Your name
            <input name="name" autoComplete="name" required maxLength={60} aria-describedby="name-hint" />
            <small id="name-hint">Shown to people on your trips.</small>
          </label>
        )}
        <label>
          Email
          <input name="email" type="email" autoComplete="email" required maxLength={254} />
        </label>
        <label>
          Password
          <input
            name="password"
            type="password"
            autoComplete={isSignup ? 'new-password' : 'current-password'}
            required
            minLength={isSignup ? 8 : undefined}
            maxLength={128}
            aria-describedby={isSignup ? 'password-hint' : undefined}
          />
          {isSignup && (
            <small id="password-hint">
              At least 8 characters. There's no password reset yet, so save it somewhere safe.
            </small>
          )}
        </label>
        {error && <p className="error" role="alert">{error}</p>}
        <button className="button" disabled={busy}>
          {isSignup ? (busy ? 'Creating account…' : 'Create an account') : busy ? 'Logging in…' : 'Log in'}
        </button>
      </form>
      <p className="swap">
        {isSignup ? (
          <>Already have an account? <Link href="/login">Log in</Link></>
        ) : (
          <>New here? <Link href="/signup">Create an account</Link></>
        )}
      </p>
    </main>
  )
}
