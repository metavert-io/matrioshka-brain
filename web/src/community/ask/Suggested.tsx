// The suggested questions ("Ask panel"): chips under the
// input while the conversation is empty, a few at a time. They turn every few
// seconds, except while the pointer or the keyboard is on them, while the
// holder is typing, or when the system asks for less motion; "More" turns
// them by hand. A chip asks its question at once.
import { useEffect, useState } from 'react'
import { SUGGESTED_SHOWN, SUGGESTED_TURN_MS, suggestionWindow } from './viral'

const reduced = () => typeof matchMedia !== 'undefined' && matchMedia('(prefers-reduced-motion: reduce)').matches

export function Suggested({ questions, typing, onPick }: { questions: string[]; typing: boolean; onPick: (q: string) => void }) {
  const [start, setStart] = useState(0)
  const [held, setHeld] = useState(false)
  const turns = questions.length > SUGGESTED_SHOWN
  useEffect(() => {
    if (!turns || held || typing || reduced()) return
    const t = setInterval(() => setStart((s) => s + SUGGESTED_SHOWN), SUGGESTED_TURN_MS)
    return () => clearInterval(t)
  }, [turns, held, typing])
  if (questions.length === 0) return null
  const shown = suggestionWindow(questions, start)
  return (
    <div
      data-testid="ask-suggested"
      className="flex flex-wrap items-center gap-1.5"
      onPointerEnter={() => setHeld(true)}
      onPointerLeave={() => setHeld(false)}
      onFocus={() => setHeld(true)}
      onBlur={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setHeld(false)
      }}
    >
      <span className="sr-only">Suggested questions</span>
      {shown.map((q) => (
        <button key={q} type="button" data-suggested={q} className="cursor-pointer rounded-full border border-line px-2.5 py-1 text-left text-xs hover:bg-surface" onClick={() => onPick(q)}>
          {q}
        </button>
      ))}
      {turns && (
        <button type="button" data-testid="ask-suggested-more" className="cursor-pointer rounded-full px-2 py-1 text-xs text-muted hover:bg-surface hover:text-ink" onClick={() => setStart((s) => s + SUGGESTED_SHOWN)}>
          More
        </button>
      )}
    </div>
  )
}
