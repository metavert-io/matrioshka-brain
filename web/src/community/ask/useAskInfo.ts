// The latest GET /api/community/ask, from ask.ts's store, for components.
import { useSyncExternalStore } from 'react'
import { askErrorNow, askInfoNow, subscribeAskInfo, type AskInfo } from './ask'

/** Undefined until asked, null when this brain has no Ask. */
export function useAskInfo(): AskInfo | null | undefined {
  return useSyncExternalStore(subscribeAskInfo, askInfoNow, askInfoNow)
}

/** Why the last read failed (null once one succeeds). */
export function useAskError(): string | null {
  return useSyncExternalStore(subscribeAskInfo, askErrorNow, askErrorNow)
}
