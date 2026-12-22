import { useEffect, useState } from 'react'

const REPO_URL = 'https://github.com/lil-scrub/itinerary'

export default function App() {
  const [api, setApi] = useState<'checking' | 'ok' | 'down'>('checking')

  useEffect(() => {
    fetch('/api/health')
      .then((r) => setApi(r.ok ? 'ok' : 'down'))
      .catch(() => setApi('down'))
  }, [])

  return (
    <div style={{ fontFamily: 'system-ui', maxWidth: 640, margin: '0 auto', padding: '4rem 1rem', minHeight: '100vh', display: 'flex', flexDirection: 'column', boxSizing: 'border-box' }}>
      <main style={{ flex: 1 }}>
        <h1>Itinerary</h1>
        <p>
          Hello, this is the landing page for "Itinerary". This is currently under construction.
        </p>
      </main>
      <footer style={{ color: '#888', fontSize: '0.85rem', borderTop: '1px solid #8884', paddingTop: '1rem' }}>
        <a href={REPO_URL} style={{ color: 'inherit' }}>View the source on GitHub</a>
        <span style={{ float: 'right' }}>API: {api}</span>
      </footer>
    </div>
  )
}
