import { useEffect, useState } from 'react'
import * as api from './api'
import { formatRate } from './currencies'
import { mediumDay } from './dates'

export default function ExchangeRate({ trip }: { trip: number }) {
  /** Undefined while loading; null when there's no rate to show. */
  const [rate, setRate] = useState<api.Rate | null>()
  useEffect(() => {
    let current = true
    api.getRate(trip).catch(() => null).then((found) => current && setRate(found))
    return () => {
      current = false
    }
  }, [trip])

  if (rate === undefined) return <p className="rate"><span>Getting the exchange rate…</span></p>
  if (rate === null) return <p className="rate"><span>The exchange rate isn't available right now.</span></p>
  return (
    <p className="rate">
      <strong>1 {rate.base} = {formatRate(rate.rate)} {rate.quote}</strong>
      <strong>1 {rate.quote} = {formatRate(1 / rate.rate)} {rate.base}</strong>
      <span>Reference rate, {mediumDay(rate.date)}</span>
    </p>
  )
}
