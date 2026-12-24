// The "Open on Jupiter" link (swap.ts): shown only once the site's settings
// say links are on and the mint is an address.
import type { ReactNode } from 'react'
import { jupiterLabel, jupiterTitle, jupiterUrl } from './swap'
import { useSwap } from './useSwap'

/** The link for `mint`, drawn by `children` when given (to match its neighbours), else as a plain link. Its words and
 * tooltip say what the site earns when the deployment set a referral (TM-54). */
export function JupiterLink({ mint, className, children }: { mint: string | null | undefined; className?: string; children?: (href: string, label: string, title: string) => ReactNode }) {
  const swap = useSwap()
  const href = jupiterUrl(mint, swap)
  if (!href) return null
  if (children) return <>{children(href, jupiterLabel(swap), jupiterTitle(swap))}</>
  return (
    <a data-testid="jupiter-link" href={href} target="_blank" rel="noopener noreferrer" title={jupiterTitle(swap)} className={className}>
      {jupiterLabel(swap)} <span aria-hidden="true">↗</span>
    </a>
  )
}
