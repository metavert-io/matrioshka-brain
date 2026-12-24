// A page left open across a deploy asks for code the new build no longer has
// (every built file's name changes with its content), and the app can't go
// on. Vite says so with a `vite:preloadError` event: reload once to pick up
// the new build. A second failure within a minute is left alone, so a real
// fault never turns into a reload loop.
export const RELOAD_KEY = 'mb-reload-after-deploy'
const WINDOW_MS = 60_000

type Win = Pick<Window, 'addEventListener'> & { location: Pick<Location, 'reload'> }
type Store = Pick<Storage, 'getItem' | 'setItem'>

export function reloadOnStaleBuild(win: Win = window, store: Store = sessionStorage, now: () => number = Date.now): void {
  win.addEventListener('vite:preloadError', (e: Event) => {
    const last = Number(store.getItem(RELOAD_KEY) ?? 0)
    if (now() - last < WINDOW_MS) return
    store.setItem(RELOAD_KEY, String(now()))
    e.preventDefault()
    win.location.reload()
  })
}
