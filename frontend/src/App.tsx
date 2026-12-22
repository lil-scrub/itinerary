import { useEffect, useState } from 'react'
import * as api from './api'
import AuthPage from './AuthPage'
import Landing from './Landing'
import { Link, navigate, usePath } from './router'
import Trips from './Trips'

const REPO_URL = 'https://github.com/lil-scrub/itinerary'

const TITLES: Record<string, string> = {
  '/': 'Itinerary: plan the trip together',
  '/signup': 'Create an account · Itinerary',
  '/login': 'Log in · Itinerary',
  '/trips': 'Your trips · Itinerary',
}

type Session = { status: 'loading' | 'out' } | { status: 'error'; message: string } | { status: 'in'; user: api.User }

export default function App() {
  const path = usePath()
  const [session, setSession] = useState<Session>({ status: 'loading' })
  const [logoutError, setLogoutError] = useState('')

  function loadSession() {
    setSession({ status: 'loading' })
    api
      .me()
      .then((user) => setSession({ status: 'in', user }))
      .catch((e: api.ApiError) =>
        setSession(e.status === 401 ? { status: 'out' } : { status: 'error', message: e.message }),
      )
  }
  useEffect(loadSession, [])

  // Signed-in people skip the forms; signed-out people can't open trips.
  const isForm = path === '/login' || path === '/signup'
  const redirect =
    session.status === 'in' && isForm ? '/trips' : session.status === 'out' && path === '/trips' ? '/login' : null
  useEffect(() => {
    if (redirect) navigate(redirect, { replace: true })
  }, [redirect])

  useEffect(() => {
    document.title = TITLES[path] ?? 'Page not found · Itinerary'
  }, [path])

  async function logOut() {
    setLogoutError('')
    try {
      await api.logout()
      setSession({ status: 'out' })
      navigate('/')
    } catch (e) {
      setLogoutError((e as Error).message)
    }
  }

  function page() {
    if (redirect) return null
    if (path === '/') return <Landing signedIn={session.status === 'in'} />
    if (isForm) {
      return (
        <AuthPage
          key={path}
          mode={path === '/login' ? 'login' : 'signup'}
          onDone={(user) => setSession({ status: 'in', user })}
        />
      )
    }
    if (path === '/trips') {
      if (session.status === 'in') return <Trips user={session.user} />
      if (session.status === 'error') {
        return (
          <main className="narrow">
            <h1>Your trips didn't load</h1>
            <p>{session.message}</p>
            <button className="button" onClick={loadSession}>Try again</button>
          </main>
        )
      }
      return <main className="narrow" aria-busy="true" />
    }
    return (
      <main className="narrow">
        <h1>This page doesn't exist</h1>
        <p>The link may be wrong or out of date.</p>
        <Link className="button" href="/">Go to the home page</Link>
      </main>
    )
  }

  return (
    <>
      <header className="bar">
        <Link className="wordmark" href="/">Itinerary</Link>
        <nav aria-label="Account">
          {session.status === 'in' && (
            <>
              <Link href="/trips">Your trips</Link>
              <button className="text-button" onClick={logOut}>Log out</button>
            </>
          )}
          {(session.status === 'out' || session.status === 'error') && (
            <>
              <Link href="/login">Log in</Link>
              <Link className="button small" href="/signup">Create an account</Link>
            </>
          )}
        </nav>
      </header>
      {logoutError && <p className="banner" role="alert">You're still logged in. {logoutError}</p>}
      {page()}
      <footer className="foot">
        <a href={REPO_URL}>View the source on GitHub</a>
      </footer>
    </>
  )
}
