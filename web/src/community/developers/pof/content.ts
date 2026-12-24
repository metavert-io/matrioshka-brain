// The Proof of Foresight docs' text, bundled at build time into the docs'
// own chunk (loaded only when a PoF page opens): the whitepaper's chapters and
// the Developer's Guide's pages (content/<part>/NN-<id>.md, in their number
// order), and SPEC.md and the pump.fun profile as copied from the protocol's
// repository by scripts/sync-pof-spec.sh (spec/source.ts says from which commits).
import { docOf, specDoc, type Docs } from './pof'
import specMd from './spec/SPEC.md?raw'
import profileMd from './spec/pumpfun.md?raw'

const whitepaper = import.meta.glob<string>('./content/whitepaper/*.md', { query: '?raw', import: 'default', eager: true })
const guide = import.meta.glob<string>('./content/guide/*.md', { query: '?raw', import: 'default', eager: true })

export const DOCS: Docs = {
  whitepaper: docOf('whitepaper', 'Whitepaper', whitepaper),
  guide: docOf('guide', 'Developer’s Guide', guide),
  spec: specDoc(specMd, profileMd),
}

export { PROFILE_SOURCE, SPEC_SOURCE } from './spec/source'
