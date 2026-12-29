import type { CapacitorConfig } from '@capacitor/cli'

const config: CapacitorConfig = {
  appId: 'com.scottlapaglia.itinerary',
  appName: 'Itinerary',
  webDir: 'dist',
  plugins: {
    SocialLogin: {
      // Leaves the other providers' SDKs out of the apps.
      providers: { google: true, apple: true, facebook: false, twitter: false },
    },
  },
}

export default config
