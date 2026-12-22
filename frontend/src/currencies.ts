/** Everyday currencies that Frankfurter, our rate source, has current rates for. */
const CODES = `
  AED AFN ALL AMD ANG AOA ARS AUD AWG AZN BAM BBD BDT BHD BIF BMD BND BOB BRL BSD BTN BWP BYN BZD
  CAD CDF CHF CLP CNY COP CRC CUP CVE CZK DJF DKK DOP DZD EGP ERN ETB EUR FJD FKP GBP GEL GHS GIP
  GMD GNF GTQ GYD HKD HNL HTG HUF IDR ILS INR IQD IRR ISK JMD JOD JPY KES KGS KHR KMF KPW KRW KWD
  KYD KZT LAK LBP LKR LRD LSL LYD MAD MDL MGA MKD MMK MNT MOP MRU MUR MVR MWK MXN MYR MZN NAD NGN
  NIO NOK NPR NZD OMR PAB PEN PGK PHP PKR PLN PYG QAR RON RSD RUB RWF SAR SBD SCR SDG SEK SGD SHP
  SLE SOS SRD SSP STN SVC SYP SZL THB TJS TMT TND TOP TRY TTD TWD TZS UAH UGX USD UYU UZS VES VND
  VUV WST XAF XCD XCG XOF XPF YER ZAR ZMW ZWG
`.trim().split(/\s+/)

let sorted: { code: string; name: string }[] | undefined

/** Currencies by name, in the person's own language. */
export function currencies() {
  if (!sorted) {
    const names = new Intl.DisplayNames(undefined, { type: 'currency' })
    sorted = CODES.map((code) => ({ code, name: names.of(code) ?? code })).sort((a, b) => a.name.localeCompare(b.name))
  }
  return sorted
}

export const currencyName = (code: string) => `${currencies().find((c) => c.code === code)?.name ?? code} (${code})`

/** Enough digits to be useful both for 26,084 dong and for 0.006184 dollars. */
export const formatRate = (rate: number) =>
  new Intl.NumberFormat(undefined, rate >= 1000 ? { maximumFractionDigits: 0 } : { maximumSignificantDigits: 4 }).format(rate)
