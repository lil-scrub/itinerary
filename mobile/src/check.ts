// Fails the typecheck if this platform.ts stops matching the website's.
import type * as Web from '../../frontend/src/platform'
import * as Mobile from './platform'

Mobile satisfies typeof Web
