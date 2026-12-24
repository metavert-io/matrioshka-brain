// The community edition's modal: a native <dialog> opened with showModal(),
// so it sits above the page (and the Brain Cam's full-screen view), keeps
// focus inside, closes on Escape and dims what's behind it; styled like the
// rest of the app. Never a browser dialog. `wide` for reading (a memo, a
// coin's card).
import { useEffect, useId, useRef, type ReactNode } from 'react'

export function Modal({ open, title, onClose, children, wide = false }: { open: boolean; title: string; onClose: () => void; children: ReactNode; wide?: boolean }) {
  const ref = useRef<HTMLDialogElement>(null)
  const id = useId()
  useEffect(() => {
    const d = ref.current
    if (!d) return
    if (open && !d.open) d.showModal()
    if (!open && d.open) d.close()
  }, [open])
  return (
    <dialog
      ref={ref}
      aria-labelledby={id}
      onCancel={(e) => {
        e.preventDefault()
        onClose()
      }}
      onClick={(e) => {
        // A click on the dimmed backdrop (the dialog itself, outside its box) closes it.
        if (e.target === e.currentTarget) onClose()
      }}
      className={`m-auto ${wide ? 'w-[min(44rem,calc(100vw-2rem))]' : 'w-[min(30rem,calc(100vw-2rem))]'} rounded-[4px] border border-line bg-card p-0 text-ink shadow-xl backdrop:bg-black/50`}
    >
      {open && (
        <div className="flex flex-col gap-4 p-5 sm:p-6">
          <h2 id={id} className="text-lg font-medium tracking-tight">
            {title}
          </h2>
          {children}
        </div>
      )}
    </dialog>
  )
}
