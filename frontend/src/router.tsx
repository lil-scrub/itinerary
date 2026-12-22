import { useSyncExternalStore, type AnchorHTMLAttributes } from 'react'

const CHANGED = 'app:navigate'

export function navigate(to: string, { replace = false } = {}) {
  if (replace) history.replaceState(null, '', to)
  else history.pushState(null, '', to)
  window.scrollTo(0, 0)
  window.dispatchEvent(new Event(CHANGED))
}

export function usePath() {
  return useSyncExternalStore(
    (notify) => {
      window.addEventListener('popstate', notify)
      window.addEventListener(CHANGED, notify)
      return () => {
        window.removeEventListener('popstate', notify)
        window.removeEventListener(CHANGED, notify)
      }
    },
    () => location.pathname,
  )
}

export function Link({ href, ...props }: AnchorHTMLAttributes<HTMLAnchorElement> & { href: string }) {
  return (
    <a
      href={href}
      onClick={(e) => {
        // Let the browser handle new-tab and new-window clicks.
        if (e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return
        e.preventDefault()
        navigate(href)
      }}
      {...props}
    />
  )
}
