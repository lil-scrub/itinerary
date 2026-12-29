import { useRef, useState } from 'react'
import * as api from './api'
import { siteUrl } from './platform'

type Props = { trip: api.Trip; busy: boolean; run: (action: () => Promise<void>) => Promise<boolean> }

export default function InviteLink({ trip, busy, run }: Props) {
  const [copied, setCopied] = useState(false)
  const input = useRef<HTMLInputElement>(null)

  if (!trip.invite_token) {
    return (
      <section className="invite">
        <h2>Invite link</h2>
        <p>Send one link to everyone. They sign in, pick their name, and can then edit the plan with you.</p>
        <button className="button" disabled={busy} onClick={() => run(() => api.createInvite(trip.id))}>
          Create invite link
        </button>
      </section>
    )
  }

  const link = `${siteUrl}/join/${trip.invite_token}`

  async function copy() {
    try {
      await navigator.clipboard.writeText(link)
      setCopied(true)
      setTimeout(() => setCopied(false), 2500)
    } catch {
      // No clipboard access: select it so they can copy it themselves.
      input.current?.select()
    }
  }

  function cancel() {
    if (window.confirm("Cancel this invite link? People who already joined stay on the trip.")) {
      run(() => api.cancelInvite(trip.id))
    }
  }

  return (
    <section className="invite">
      <h2>Invite link</h2>
      <p>Anyone with this link can join and edit the plan, so only send it to people you want on the trip.</p>
      <div className="copy">
        <input ref={input} readOnly value={link} aria-label="Invite link" onFocus={(e) => e.target.select()} />
        <button className="button" onClick={copy}>{copied ? 'Copied' : 'Copy link'}</button>
      </div>
      <span className="visually-hidden" role="status">{copied ? 'Link copied' : ''}</span>
      <button className="text-button delete" disabled={busy} onClick={cancel}>Cancel link</button>
    </section>
  )
}
