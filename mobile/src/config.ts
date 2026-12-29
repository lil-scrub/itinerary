// Not secrets: these ship inside the apps, and Google's IDs are in the website's sign-in links too.

/** The live site, which the apps' API calls and shared links go to. `VITE_SITE_URL` overrides it. */
export const SITE_URL: string = import.meta.env.VITE_SITE_URL ?? 'https://itinerary.scottlapaglia.com'

/** The website's OAuth client. The apps name it as their server, so ID tokens are issued for it. */
export const GOOGLE_WEB_CLIENT_ID = '645881595249-k3m6a9auhh369em2cdjoaeojd4ubonb2.apps.googleusercontent.com'

/** The iOS OAuth client. Empty hides Google sign-in on iOS. Its reversed form is a URL scheme in ios/App/App/Info.plist. */
export const GOOGLE_IOS_CLIENT_ID = ''
