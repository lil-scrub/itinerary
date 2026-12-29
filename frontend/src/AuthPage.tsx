import { useEffect, useState, type FormEvent } from 'react'
import * as api from './api'
import { nativeSignIn } from './platform'
import { Link } from './router'

type Props = { mode: 'login' | 'signup'; onDone: (user: api.User) => void }

export default function AuthPage({ mode, onDone }: Props) {
  const isSignup = mode === 'signup'
  const [error, setError] = useState(() =>
    new URLSearchParams(location.search).get('error') === 'google'
      ? "Google sign-in didn't work. Please try again."
      : '',
  )
  const [busy, setBusy] = useState(false)

  const [providers, setProviders] = useState({ google: false, apple: false })
  useEffect(() => {
    // If this fails, the password form still works.
    api.providers().then(setProviders, () => {})
  }, [])
  // In the apps, each button needs both the server and the phone to support it.
  const nativeGoogle = nativeSignIn?.google
  const google = providers.google && (!nativeSignIn || nativeGoogle)
  const apple = providers.apple && nativeSignIn?.apple

  async function signInWith(provider: () => Promise<api.User>) {
    setBusy(true)
    setError('')
    try {
      onDone(await provider())
    } catch (err) {
      // Closing the sign-in sheet isn't an error.
      if ((err as { code?: string }).code !== 'USER_CANCELLED') setError((err as Error).message)
      setBusy(false)
    }
  }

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
      {apple && (
        <button className="apple" disabled={busy} onClick={() => signInWith(apple)}>
          <AppleLogo />
          Continue with Apple
        </button>
      )}
      {google &&
        (nativeGoogle ? (
          <button className="google" disabled={busy} onClick={() => signInWith(nativeGoogle)}>
            <GoogleLogo />
            Continue with Google
          </button>
        ) : (
          <a className="google" href="/api/auth/google">
            <GoogleLogo />
            Continue with Google
          </a>
        ))}
      {(google || apple) && <p className="or">or use your email</p>}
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

function AppleLogo() {
  return (
    <svg viewBox="0 0 17 20" width="17" height="20" aria-hidden="true">
      <path fill="currentColor" d="M14.2 10.6c0-2.6 2.1-3.8 2.2-3.9-1.2-1.8-3.1-2-3.7-2-1.6-.2-3.1.9-3.9.9-.8 0-2-.9-3.4-.9C3.7 4.8 2 5.8 1.1 7.4c-1.9 3.3-.5 8.1 1.3 10.8.9 1.3 2 2.7 3.4 2.7 1.4-.1 1.9-.9 3.5-.9s2.1.9 3.5.9c1.5 0 2.4-1.3 3.3-2.6 1-1.5 1.5-3 1.5-3-.1 0-2.9-1.1-2.9-4.3zM11.6 3c.7-.9 1.2-2.1 1.1-3.3-1 0-2.3.7-3 1.6-.7.8-1.3 2-1.1 3.2 1.1.1 2.3-.6 3-1.5z" />
    </svg>
  )
}

function GoogleLogo() {
  return (
    <svg viewBox="0 0 48 48" width="20" height="20" aria-hidden="true">
      <path fill="#EA4335" d="M24 9.5c3.54 0 6.71 1.22 9.21 3.6l6.85-6.85C35.9 2.38 30.47 0 24 0 14.62 0 6.51 5.38 2.56 13.22l7.98 6.19C12.43 13.72 17.74 9.5 24 9.5z" />
      <path fill="#4285F4" d="M46.98 24.55c0-1.57-.15-3.09-.38-4.55H24v9.02h12.94c-.58 2.96-2.26 5.48-4.78 7.18l7.73 6c4.51-4.18 7.09-10.36 7.09-17.65z" />
      <path fill="#FBBC05" d="M10.53 28.59c-.48-1.45-.76-2.99-.76-4.59s.27-3.14.76-4.59l-7.98-6.19C.92 16.46 0 20.12 0 24c0 3.88.92 7.54 2.56 10.78l7.97-6.19z" />
      <path fill="#34A853" d="M24 48c6.48 0 11.93-2.13 15.89-5.81l-7.73-6c-2.15 1.45-4.92 2.3-8.16 2.3-6.26 0-11.57-4.22-13.47-9.91l-7.98 6.19C6.51 42.62 14.62 48 24 48z" />
    </svg>
  )
}
