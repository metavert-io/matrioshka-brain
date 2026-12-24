// How the site words a coin none of its checks failed (threat model TM-7,
// TM-53; the server's community/claims.rs). "Passed" reads as a safety rating,
// yet every fact the checks read (authorities, holders, the pool) is in the
// coin creator's hands, so a creator can meet them on purpose.

export const NOT_A_RATING = 'not a safety rating'

/** "no failed check among 4 automated chain checks". */
export function noneFailed(n: number, chain = false): string {
  return `no failed check among ${n} automated ${chain ? 'chain ' : ''}${n === 1 ? 'check' : 'checks'}`
}

/** A sentence's start: "No failed check among 4 automated checks (not a safety rating)". */
export function noneFailedLine(n: number, chain = false): string {
  const s = noneFailed(n, chain)
  return `${s.charAt(0).toUpperCase()}${s.slice(1)} (${NOT_A_RATING})`
}

/** A count's label, where "Passed" stood. */
export const NONE_FAILED_LABEL = 'No check failed'

/** One rule's outcome when it didn't fail. */
export const RULE_OK = 'OK'

/** The line beside the Brain Cam and the stream: what the checks are not. */
export const CHECKS_NOTE = 'The checks read facts a coin’s creator controls: a coin none of them failed is not rated safe.'

/** Whether a sentence calls a coin "passed" (what TM-53 removes). */
export const saysPassed = (s: string): boolean => /\bpass(ed|es)?\b/i.test(s)
