export type User = { id: number; email: string; name: string }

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
    res = await fetch(`/api${path}`, {
      method,
      headers: body === undefined ? undefined : { 'Content-Type': 'application/json' },
      body: body === undefined ? undefined : JSON.stringify(body),
    })
  } catch {
    throw new ApiError(0, "Can't reach the server. Check your connection and try again.")
  }
  if (!res.ok) {
    const data = await res.json().catch(() => null)
    throw new ApiError(res.status, data?.error ?? 'Something went wrong. Please try again.')
  }
  return res.status === 204 ? (undefined as T) : res.json()
}

export const signup = (body: { name: string; email: string; password: string }) =>
  request<User>('POST', '/auth/signup', body)
export const login = (body: { email: string; password: string }) =>
  request<User>('POST', '/auth/login', body)
export const logout = () => request<void>('POST', '/auth/logout')
export const providers = () => request<{ google: boolean }>('GET', '/auth/providers')
export const me = () => request<User>('GET', '/auth/me')
