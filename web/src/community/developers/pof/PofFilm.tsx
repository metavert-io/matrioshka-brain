// The Proof of Foresight film on the section's first page. The brain's public films list (GET /api/community/films)
// says whether it has been uploaded; until then nothing shows. It plays from this site (media-src 'self'), its
// captions burned in, and nothing loads before Play.
import { useEffect, useState } from 'react'
import { filmOf, type PofFilm as Film } from './pof'

export function PofFilm() {
  const [film, setFilm] = useState<Film | null>(null)
  useEffect(() => {
    let live = true
    fetch('/api/community/films')
      .then((r) => (r.ok ? r.json() : null))
      .then((v: unknown) => {
        if (live) setFilm(filmOf(v))
      })
      .catch(() => {})
    return () => {
      live = false
    }
  }, [])
  if (!film) return null
  return (
    <section aria-label="The film" className="flex min-w-0 flex-col gap-3" data-testid="pof-film">
      <h2 className="text-lg font-medium tracking-tight">{film.title}</h2>
      <video
        controls
        preload="none"
        playsInline
        poster={film.poster ?? undefined}
        src={film.url}
        aria-label={film.title}
        className="aspect-video w-full max-w-[960px] rounded-[4px] border border-line bg-black"
        data-testid="pof-film-video"
      />
      {film.note && <p className="max-w-[70ch] text-sm leading-relaxed text-muted">{film.note}</p>}
    </section>
  )
}
