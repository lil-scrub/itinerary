import type { User } from './api'

export default function Trips({ user }: { user: User }) {
  return (
    <main className="narrow">
      <h1>Your trips</h1>
      <p>
        You're logged in as {user.name} ({user.email}).
      </p>
      <p className="empty">No trips yet. Creating trips is the next part being built.</p>
    </main>
  )
}
