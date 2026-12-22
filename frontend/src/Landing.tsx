import { Link } from './router'

const STOPS = [
  { time: '09:30', place: 'Pastéis de Belém', note: 'Go early, the line gets long', by: 'Mum' },
  { time: '11:00', place: 'Jerónimos Monastery', note: 'Five minutes on foot', by: 'You' },
  { time: '13:30', place: 'Lunch at Time Out Market', note: 'Everyone picks their own', by: 'Theo' },
  { time: '16:00', place: 'Tram 28 up to Graça', note: 'Or a taxi if legs give out', by: 'Grandad' },
  { time: '20:00', place: 'Sunset at Senhora do Monte', note: 'Bring a jacket', by: 'You' },
]

export default function Landing({ signedIn }: { signedIn: boolean }) {
  return (
    <main>
      <section className="hero">
        <div className="pitch">
          <h1>Plan the trip together.</h1>
          <p className="lead">
            One shared schedule for family and friends, with every stop, time and address in the
            same place. Everyone you invite can add to it.
          </p>
          {signedIn ? (
            <Link className="button" href="/trips">Go to your trips</Link>
          ) : (
            <Link className="button" href="/signup">Create an account</Link>
          )}
          <p className="status">
            Still being built: you can plan your own trips today, and inviting people is next.
          </p>
        </div>

        <figure className="day">
          <figcaption>
            <span>Example day</span>
            <strong>Saturday in Lisbon</strong>
          </figcaption>
          <ol className="route">
            {STOPS.map((s) => (
              <li key={s.time}>
                <time>{s.time}</time>
                <div>
                  <strong>{s.place}</strong>
                  <span>{s.note}</span>
                </div>
                <span className="by">{s.by === 'You' ? 'Added by you' : `Added by ${s.by}`}</span>
              </li>
            ))}
          </ol>
        </figure>
      </section>

      <section className="how" aria-labelledby="how">
        <h2 id="how">How it will work</h2>
        <ol>
          <li>
            <h3>Start a trip</h3>
            <p>Give it a name and dates. You get a page for each day.</p>
          </li>
          <li>
            <h3>Send the invite link</h3>
            <p>Text it to whoever's coming. You can cancel the link at any time.</p>
          </li>
          <li>
            <h3>Fill in the days</h3>
            <p>Everyone adds stops and moves them around until the plan works.</p>
          </li>
        </ol>
      </section>
    </main>
  )
}
