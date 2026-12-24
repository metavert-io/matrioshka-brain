// Wallet Forensics' minimum (MATRIOSHKA held plus staked; the owner setting
// community.wallets.min_hold), as the brain says it now, for pages that
// describe the section (Developers, Developer keys). Read once a page load
// from GET /api/community/forensics/access (no forensics data in it); a read
// that fails is tried again by the next page that asks. Never a number of our
// own: until it is read, words say "the minimum holding the site sets".
import { useEffect, useState } from 'react'
import { ACCESS, accessOf, getAnswer, minimumWords } from './forensics.ts'

let asked: Promise<number | null> | null = null

function read(): Promise<number | null> {
  asked ??= getAnswer(ACCESS, accessOf).then((g) => {
    const n = g.kind === 'ok' ? g.v.minHold : null
    if (n == null) asked = null
    return n
  })
  return asked
}

/** "at least 200,000 MATRIOSHKA" with the brain's number, else words without one. */
export function useForensicsMinimum(): string {
  const [n, setN] = useState<number | null>(null)
  useEffect(() => {
    let live = true
    void read().then((v) => {
      if (live) setN(v)
    })
    return () => {
      live = false
    }
  }, [])
  return minimumWords(n)
}
