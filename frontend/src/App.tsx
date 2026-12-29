import { Fragment, lazy, Suspense, useEffect, useState } from 'react'
import * as api from './api'
import AccountPage from './AccountPage'
import AuthPage from './AuthPage'
import { ChangeBanner, ChangeToast, useChanges } from './changes'
import JoinPage, { pendingInvite } from './JoinPage'
import Landing from './Landing'
import PeoplePage from './PeoplePage'
import { Link, navigate, usePath } from './router'
import { EditTrip, NewTrip } from './TripForm'
import TripPage from './TripPage'
import Trips from './Trips'

const REPO_URL = 'https://github.com/lil-scrub/itinerary'

// Vite replaces DEV with false in production builds, which drops the switcher from the bundle.
const DevSwitcher = import.meta.env.DEV ? lazy(() => import('./DevSwitcher')) : null

const TITLES: Record<string, string> = {
  '/': 'Itinerary: plan the trip together',
  '/signup': 'Create an account · Itinerary',
  '/login': 'Log in · Itinerary',
  '/account': 'Your account · Itinerary',
  '/trips': 'Your trips · Itinerary',
  '/trips/new': 'Plan a trip · Itinerary',
}

type Session = { status: 'loading' | 'out' } | { status: 'error'; message: string } | { status: 'in'; user: api.User }

export default function App() {
  const path = usePath()
  const [session, setSession] = useState<Session>({ status: 'loading' })
  const [logoutError, setLogoutError] = useState('')
  const { changes, toast, closeToast, dismiss } = useChanges(session.status === 'in' ? session.user.id : null)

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
  useEffect(() => {
    const signedOut = () => setSession({ status: 'out' })
    window.addEventListener(api.SIGNED_OUT, signedOut)
    return () => window.removeEventListener(api.SIGNED_OUT, signedOut)
  }, [])

  // Signed-in people skip the forms; signed-out people can't open trips.
  // Google sign-in always comes back to /trips, so a waiting invite is picked up there too.
  const trip = path.match(/^\/trips\/(\d+)(\/edit|\/people)?$/)
  const invite = path.match(/^\/join\/([\w-]+)$/)
  const isPrivate = path === '/trips' || path === '/trips/new' || path === '/account' || trip !== null
  const isForm = path === '/login' || path === '/signup'
  const redirect =
    session.status === 'in' && (isForm || path === '/trips') ? (pendingInvite() ?? '/trips') : session.status === 'out' && isPrivate ? '/login' : null
  useEffect(() => {
    if (redirect && redirect !== path) navigate(redirect, { replace: true })
  }, [redirect, path])

  useEffect(() => {
    // Trip pages set their own title once the trip loads.
    document.title = TITLES[path] ?? (/^\/(trips|join)\//.test(path) ? 'Itinerary' : 'Page not found · Itinerary')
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
    if (redirect && redirect !== path) return null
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
    if (invite && session.status !== 'loading') {
      return <JoinPage key={invite[1]} token={invite[1]} user={session.status === 'in' ? session.user : null} />
    }
    if (invite) return <main className="narrow" aria-busy="true" />
    if (isPrivate) {
      if (session.status === 'in') {
        if (path === '/trips') return <Trips user={session.user} />
        if (path === '/trips/new') return <NewTrip user={session.user} />
        if (path === '/account') {
          const deleted = () => {
            setSession({ status: 'out' })
            navigate('/')
          }
          return <AccountPage user={session.user} onSaved={(user) => setSession({ status: 'in', user })} onDeleted={deleted} />
        }
        const id = Number(trip![1])
        if (trip![2] === '/people') return <PeoplePage key={id} id={id} user={session.user} />
        return trip![2] ? <EditTrip key={id} id={id} user={session.user} /> : <TripPage key={id} id={id} user={session.user} changes={changes.filter((c) => c.trip_id === id)} onDismiss={dismiss} />
      }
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
              <Link href="/account">Account</Link>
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
      {(path === '/' || path === '/trips') && <ChangeBanner changes={changes} onDismiss={dismiss} linkTrips />}
      {/* A different user means different data, so start the page over. */}
      <Fragment key={session.status === 'in' ? session.user.id : 'out'}>{page()}</Fragment>
      <ChangeToast changes={toast} onClose={closeToast} />
      <footer className="foot">
        <a href={REPO_URL}>View the source on GitHub</a>
      </footer>
      {DevSwitcher && (
        <Suspense>
          <DevSwitcher
            current={session.status === 'in' ? session.user : undefined}
            onSwitch={(user) => {
              setSession({ status: 'in', user })
              if (path === '/') navigate('/trips')
            }}
          />
        </Suspense>
      )}
    </>
  )
}
