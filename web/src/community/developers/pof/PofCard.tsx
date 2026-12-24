// Proof of Foresight on the Developers overview: what it is in a sentence, and its four parts.
import { Section } from '../parts'
import { POF_DOCS, pofHref } from './routes'

export function PofCard() {
  return (
    <Section title="Proof of Foresight" note="An open, token-free protocol for forecast track records a stranger can audit; this brain will be its first producer. pof/1 draft 2.">
      <p className="flex flex-wrap gap-x-5 gap-y-1" data-testid="dev-pof">
        {POF_DOCS.map((d) => (
          <a key={d.id} href={pofHref(d.id)}>
            {d.label}
          </a>
        ))}
      </p>
    </Section>
  )
}
