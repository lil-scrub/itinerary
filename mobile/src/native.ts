// Behavior only the apps need. Nothing here changes the pages themselves.
import { App } from '@capacitor/app'
import { Browser } from '@capacitor/browser'

// Links to other sites, like Google Maps and FlightAware, open in an in-app browser sheet, not the
// app's own view.
document.addEventListener(
  'click',
  (e) => {
    const link = (e.target as Element).closest?.('a[href]') as HTMLAnchorElement | null
    if (!link || link.origin === location.origin || !/^https?:$/.test(link.protocol)) return
    e.preventDefault()
    Browser.open({ url: link.href })
  },
  true,
)

// Android's back gesture goes back a page, or leaves the app from the first one.
App.addListener('backButton', ({ canGoBack }) => {
  if (canGoBack) history.back()
  else App.exitApp()
})
