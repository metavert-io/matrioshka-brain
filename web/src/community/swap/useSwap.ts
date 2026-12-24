// The site's "Open on Jupiter" settings for a page (swap.ts): none until read.
import { useEffect, useState } from 'react'
import { SWAP_UNKNOWN, loadSwap, type Swap } from './swap'

export function useSwap(): Swap {
  const [s, setS] = useState<Swap>(SWAP_UNKNOWN)
  useEffect(() => {
    let live = true
    loadSwap().then((x) => live && setS(x))
    return () => {
      live = false
    }
  }, [])
  return s
}
