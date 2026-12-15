// The landing view's short introduction for first-time visitors.

export const REPO_URL = 'https://github.com/metavert-io/matrioshka-brain'
/** The README's section on connecting an agent over MCP. */
export const AGENT_DOCS_URL = `${REPO_URL}#use-it-from-claude-code`
/** Set once the visitor hides the introduction; it stays hidden after that. */
export const INTRO_KEY = 'mb.intro_dismissed'

type Store = Pick<Storage, 'getItem' | 'setItem'>

/** Whether the visitor has hidden the introduction. Storage that throws
 * (private modes, blocked cookies) counts as not hidden. */
export function introHidden(store: Store | null | undefined): boolean {
  try {
    return store?.getItem(INTRO_KEY) === '1'
  } catch {
    return false
  }
}

/** Remembers that the introduction was hidden; never throws. */
export function hideIntro(store: Store | null | undefined): void {
  try {
    store?.setItem(INTRO_KEY, '1')
  } catch {
    // Not remembered: it shows again on the next visit.
  }
}
