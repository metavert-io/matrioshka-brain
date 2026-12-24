import { useEffect, useState } from 'react'
import { braincamMode } from './community/braincam/broadcast'
import { devPage, ownerPage, type DevPage, type OwnerPage } from './community/developers/developers'
import { pageRoute } from './community/share/share'
import { slugOfHash } from './community/narratives/narratives'
import { pofRoute, type PofRoute } from './community/developers/pof/routes'

export type Route =
  | { view: 'system' }
  | { view: 'markets' }
  | { view: 'execution' }
  | { view: 'asset'; address: string }
  | { view: 'discover' }
  | { view: 'agenda' }
  | { view: 'opportunities'; name?: string }
  | { view: 'memo'; id: number }
  | { view: 'lab'; model?: string }
  | { view: 'live' }
  | { view: 'chat' }
  | { view: 'proofs'; record?: string }
  | { view: 'community' }
  | { view: 'braincam'; stream: boolean; broadcast: boolean; scale?: number; bloom?: number }
  | { view: 'check'; mint?: string }
  | { view: 'developers'; page: DevPage }
  | PofRoute
  | { view: 'owner'; page: OwnerPage }
  | { view: 'share'; id: string }
  | { view: 'brief'; date: string }
  | { view: 'watch' }
  | { view: 'telegram' }
  | { view: 'strategy' }
  | { view: 'record' }
  | { view: 'narratives'; slug: string | null }
  | { view: 'forensics'; parts: string[] }

function parse(hash: string, path = typeof location === 'undefined' ? '/' : location.pathname): Route {
  const parts = hash.replace(/^#\/?/, '').split('/')
  if (hash === '' || hash === '#') return pageRoute(path) ?? { view: 'system' } // the bare address: a shared answer (/s/<id>) or a brief (/brief/<date>)
  if (parts[0] === 'holders' || parts[0] === 'community') return { view: 'community' }
  if (parts[0] === 'braincam') return { view: 'braincam', ...braincamMode(parts[1]) }
  if (parts[0] === 'ask') return { view: 'braincam', stream: false, broadcast: false } // Ask the Brain's panel opens over it
  if (parts[0] === 'check') return { view: 'check', mint: /^[1-9A-HJ-NP-Za-km-z]{32,44}$/.test(parts[1] ?? '') ? parts[1] : undefined }
  if (parts[0] === 'developers' && parts[1] === 'pof') return pofRoute(parts.slice(2))
  if (parts[0] === 'developers') return { view: 'developers', page: devPage(parts[1]) }
  if (parts[0] === 'owner' && ownerPage(parts[1])) return { view: 'owner', page: ownerPage(parts[1])! }
  if (parts[0] === 'watch') return { view: 'watch' }
  if (parts[0] === 'telegram') return { view: 'telegram' }
  if (parts[0] === 'strategy') return { view: 'strategy' }
  if (parts[0] === 'record') return { view: 'record' }
  if (parts[0] === 'narratives') return { view: 'narratives', slug: slugOfHash(parts[1]) }
  if (parts[0] === 'forensics') return { view: 'forensics', parts: parts.slice(1) } // Wallet Forensics: #/forensics[/wallet/<a>|/coin/<m>|/group/<id>]
  if (parts[0] === 'markets') return { view: 'markets' }
  if (parts[0] === 'execution') return { view: 'execution' }
  if (parts[0] === 'live') return { view: 'live' }
  if (parts[0] === 'chat') return { view: 'chat' }
  if (parts[0] === 'proofs') {
    let record: string | undefined
    try {
      record = parts.slice(1).join('/') ? decodeURIComponent(parts.slice(1).join('/')) : undefined
    } catch {
      record = parts.slice(1).join('/')
    }
    return { view: 'proofs', record }
  }
  if (parts[0] === 'lab') return { view: 'lab', model: /^[0-9a-f]{8,64}$/i.test(parts[1] ?? '') ? parts[1].toLowerCase() : undefined }
  if (parts[0] === 'pool' && parts[1]) return { view: 'asset', address: parts[1] }
  if (parts[0] === 'discover') return { view: 'discover' }
  if (parts[0] === 'agenda') return { view: 'agenda' }
  if (parts[0] === 'opportunities') return { view: 'opportunities', name: parts[1] ? decodeURIComponent(parts[1]) : undefined }
  if (parts[0] === 'memo' && /^\d+$/.test(parts[1] ?? '')) return { view: 'memo', id: Number(parts[1]) }
  return { view: 'system' }
}

/** The view named in the URL's hash: #/, #/check[/<mint>], #/markets, #/execution, #/pool/<address>,
 * #/discover, #/agenda, #/opportunities[/<policy>], #/memo/<id>, #/lab[/<model hash>], #/live, #/chat,
 * #/proofs[/<record>] (a journal seq, policy:<hash>, model:<hash>, memo:<id>, proposal:<id>). */
export function useRoute(): Route {
  const [route, setRoute] = useState(() => parse(location.hash))
  useEffect(() => {
    const on = () => {
      setRoute(parse(location.hash))
      // A change of view inside a page (forensics' `settle`) stays where the reader is.
      if (!(history.state as { stay?: boolean } | null)?.stay) window.scrollTo(0, 0)
    }
    addEventListener('hashchange', on)
    return () => removeEventListener('hashchange', on)
  }, [])
  return route
}
