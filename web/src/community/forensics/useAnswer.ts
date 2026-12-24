// One of the section's answers, asked whenever its path changes (null: ask nothing). What an earlier path answered
// is never shown for a later one; a new `again` asks the same path again, keeping the last answer until then.
import { useEffect, useState } from 'react'
import { getAnswer, type Got } from './forensics'

export function useAnswer<T>(path: string | null, read: (v: unknown) => T | null, again = 0): Got<T> | null {
  const [s, set] = useState<{ path: string | null; got: Got<T> | null }>({ path: null, got: null })
  useEffect(() => {
    if (!path) return
    let live = true
    void getAnswer(path, read).then((got) => {
      if (live) set({ path, got })
    })
    return () => {
      live = false
    }
  }, [path, read, again])
  return s.path === path ? s.got : null
}
