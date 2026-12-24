// The Terms of Service and Privacy Policy this edition links to, the line
// every sign-in message carries (the brain refuses a login without it and
// records each agreement), and the browser's memory of the clickwrap: agreed
// once per browser and per terms URL, so a later "Connect wallet" goes
// straight to the wallet. The signed line stays in every sign-in either way.

export const TERMS_URL = 'https://metavert.io/terms-of-service'
export const PRIVACY_URL = 'https://metavert.io/privacy-policy'
/** The sentence that ends the sign-in message's statement (siws.rs TERMS_LINE). */
export const TERMS_LINE = `By signing in, I agree to the Terms of Service at ${TERMS_URL}.`

type Store = Pick<Storage, 'getItem' | 'setItem'> | null | undefined

/** The localStorage key for an agreement to the terms at `url`. */
export const agreementKey = (url: string = TERMS_URL) => `mb.community.terms_agreed:${url}`

/** Whether this browser has agreed to the terms at `url` (the clickwrap). */
export function hasAgreed(store: Store, url: string = TERMS_URL): boolean {
  try {
    return !!store?.getItem(agreementKey(url))
  } catch {
    return false
  }
}

/** Remembers the agreement (when, as ISO time); a full or blocked storage only means the clickwrap shows again. */
export function rememberAgreement(store: Store, now: Date, url: string = TERMS_URL): void {
  try {
    store?.setItem(agreementKey(url), now.toISOString())
  } catch {
    // Private mode or a full store: ask again next time.
  }
}
