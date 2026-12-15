import { useEffect, useState } from 'react'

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

function parse(hash: string): Route {
  const parts = hash.replace(/^#\/?/, '').split('/')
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

/** The view named in the URL's hash: #/, #/markets, #/execution, #/pool/<address>,
 * #/discover, #/agenda, #/opportunities[/<policy>], #/memo/<id>, #/lab[/<model hash>], #/live, #/chat,
 * #/proofs[/<record>] (a journal seq, policy:<hash>, model:<hash>, memo:<id>, proposal:<id>). */
export function useRoute(): Route {
  const [route, setRoute] = useState(() => parse(location.hash))
  useEffect(() => {
    const on = () => {
      setRoute(parse(location.hash))
      window.scrollTo(0, 0)
    }
    addEventListener('hashchange', on)
    return () => removeEventListener('hashchange', on)
  }, [])
  return route
}
