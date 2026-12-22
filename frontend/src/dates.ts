// Trip days are plain 'YYYY-MM-DD' strings with no time zone. Formatting in UTC keeps them on the right day.
const DAY_MS = 86_400_000

const format = (day: string, options: Intl.DateTimeFormatOptions) =>
  new Intl.DateTimeFormat(undefined, { ...options, timeZone: 'UTC' }).format(Date.parse(day))

export const longDay = (day: string) => format(day, { weekday: 'long', day: 'numeric', month: 'long' })
export const mediumDay = (day: string) => format(day, { day: 'numeric', month: 'short' })
export const shortDay = (day: string) => format(day, { weekday: 'short', day: 'numeric' })

export function dateRange(start: string, end: string) {
  const f = new Intl.DateTimeFormat(undefined, { day: 'numeric', month: 'short', year: 'numeric', timeZone: 'UTC' })
  return f.formatRange(Date.parse(start), Date.parse(end))
}

export function daysBetween(start: string, end: string) {
  const days: string[] = []
  for (let t = Date.parse(start); t <= Date.parse(end); t += DAY_MS) days.push(new Date(t).toISOString().slice(0, 10))
  return days
}

/** Today where the person is, not in UTC. */
export function today() {
  const d = new Date()
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`
}
