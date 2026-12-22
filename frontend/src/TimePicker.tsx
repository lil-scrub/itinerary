import { useState } from 'react'

const HOURS = Array.from({ length: 24 }, (_, h) => String(h).padStart(2, '0'))
const MINUTES = Array.from({ length: 12 }, (_, i) => String(i * 5).padStart(2, '0'))

// The same 12- or 24-hour style the browser uses in its own time fields.
const hourFormat = new Intl.DateTimeFormat(undefined, { hour: 'numeric' })
const hourLabel = (h: string) => hourFormat.format(new Date(2000, 0, 1, Number(h)))

type Props = {
  /** `HH:MM`, or empty for any time. */
  value: string
  onChange: (value: string) => void
}

/** A time field to type in, with buttons to pick from: not every browser has a picker of its own. */
export default function TimePicker({ value, onChange }: Props) {
  const [open, setOpen] = useState(false)
  const [hour, minute] = value ? value.split(':') : ['', '']

  return (
    <fieldset className="time-picker">
      <legend>Start time</legend>
      <div className="time-field">
        <input type="time" aria-label="Start time" value={value} onChange={(e) => onChange(e.target.value)} />
        <button type="button" className="text-button" aria-expanded={open} onClick={() => setOpen(!open)}>
          {open ? 'Done' : 'Pick a time'}
        </button>
      </div>
      {open && (
        <div className="time-choices">
          <div role="group" aria-label="Hour">
            {HOURS.map((h) => (
              <button key={h} type="button" aria-pressed={h === hour} onClick={() => onChange(`${h}:${minute || '00'}`)}>
                {hourLabel(h)}
              </button>
            ))}
          </div>
          <div role="group" aria-label="Minutes">
            {MINUTES.map((m) => (
              <button key={m} type="button" aria-pressed={m === minute} disabled={!hour} onClick={() => onChange(`${hour}:${m}`)}>
                :{m}
              </button>
            ))}
          </div>
          {value && <button type="button" className="text-button" onClick={() => onChange('')}>Clear time</button>}
        </div>
      )}
    </fieldset>
  )
}
