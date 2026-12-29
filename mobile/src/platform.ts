// The apps' version of frontend/src/platform.ts. The app's pages come from the phone, not the site,
// so API calls go to the site by its full URL and carry the session as a bearer token.
import { Capacitor } from '@capacitor/core'
import { Preferences } from '@capacitor/preferences'
import { SocialLogin } from '@capgo/capacitor-social-login'
import type { User } from '../../frontend/src/api'
import type { NativeSignIn } from '../../frontend/src/platform'
import { GOOGLE_IOS_CLIENT_ID, GOOGLE_WEB_CLIENT_ID, SITE_URL } from './config'

const TOKEN_KEY = 'session-token'
/** Responses to these carry a new session token. */
const SIGN_INS = ['/auth/signup', '/auth/login', '/auth/native/google', '/auth/native/apple']

let token: string | null = null
const loaded = Preferences.get({ key: TOKEN_KEY }).then((r) => {
  token = r.value
})

async function remember(value: string | null) {
  token = value
  await (value ? Preferences.set({ key: TOKEN_KEY, value }) : Preferences.remove({ key: TOKEN_KEY }))
}

export async function apiFetch(path: string, init: RequestInit): Promise<Response> {
  await loaded
  const headers = new Headers(init.headers)
  // Asks for the session in the body rather than as a cookie.
  headers.set('X-Client', 'app')
  if (token) headers.set('Authorization', `Bearer ${token}`)
  const res = await fetch(`${SITE_URL}/api${path}`, { ...init, headers })

  if (res.ok && SIGN_INS.includes(path)) {
    const body = await res.clone().json()
    await remember(body.token)
  } else if ((res.ok && (path === '/auth/logout' || (path === '/account' && init.method === 'DELETE'))) || (res.status === 401 && token)) {
    await remember(null)
  }
  return res
}

export const siteUrl = SITE_URL

let ready: Promise<void> | undefined
function initialize() {
  ready ??= SocialLogin.initialize({
    google: { webClientId: GOOGLE_WEB_CLIENT_ID, iOSClientId: GOOGLE_IOS_CLIENT_ID, iOSServerClientId: GOOGLE_WEB_CLIENT_ID },
    apple: {},
  })
  return ready
}

/** Trades the provider's ID token for one of our sessions. */
async function exchange(provider: 'google' | 'apple', idToken: string | null, name?: string): Promise<User> {
  if (!idToken) throw new Error("That sign-in didn't work. Please try again.")
  const res = await apiFetch(`/auth/native/${provider}`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ id_token: idToken, name }),
  })
  const body = await res.json().catch(() => null)
  if (!res.ok) throw new Error(body?.error ?? "That sign-in didn't work. Please try again.")
  const { token: _, ...user } = body
  return user
}

async function google() {
  await initialize()
  const { result } = await SocialLogin.login({ provider: 'google', options: { scopes: ['email', 'profile'] } })
  return exchange('google', 'idToken' in result ? result.idToken : null)
}

async function apple() {
  await initialize()
  const { result } = await SocialLogin.login({ provider: 'apple', options: { scopes: ['name', 'email'] } })
  // Apple only shares the name the first time, and never in the token.
  const name = [result.profile.givenName, result.profile.familyName].filter(Boolean).join(' ')
  return exchange('apple', result.idToken, name || undefined)
}

const platform = Capacitor.getPlatform()
export const nativeSignIn: NativeSignIn = {
  google: platform === 'android' || GOOGLE_IOS_CLIENT_ID ? google : undefined,
  // Android would need Apple's web flow, and Google Play doesn't ask for it.
  apple: platform === 'ios' ? apple : undefined,
}
