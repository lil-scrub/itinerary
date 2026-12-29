// What differs between the website and the mobile apps. This is the website's version. The mobile
// build swaps in mobile/src/platform.ts instead, which must export the same things.
import type { User } from './api'

/** Sign-in the app does through the phone, in place of the website's Google redirect. */
export type NativeSignIn = { google?: () => Promise<User>; apple?: () => Promise<User> }

/** Calls the API. `path` comes after /api. */
export const apiFetch = (path: string, init: RequestInit): Promise<Response> => fetch(`/api${path}`, init)

/** Where links people share should point. */
export const siteUrl = location.origin

export const nativeSignIn: NativeSignIn | null = null
