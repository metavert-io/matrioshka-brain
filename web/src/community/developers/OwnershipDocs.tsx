// Developers → Ownership map (#/developers/ownership): the ownership model
// `ownership/1` for other systems. What a map holds, the link types and how
// sure each is, the measures, how to ask for one (public for one token at
// the public depth; deeper or several at once with a developer key), the
// MCP tool, the feed's `ownership` events, the CLI, and how to recompute a
// map from Solana. Every statement follows the code: crates/service/src/
// community/ownership/ (model.rs, read.rs, serve.rs, labels.rs) and
// docs/ownership-1.md.
import { PageHeader } from '../../components/ui'
import { SITE } from './developers'
import { C, Code, Facts, Section } from './parts'

const API = `${SITE}/api/v1`

const CURL_ONE = `curl -s ${API}/ownership/31Y7i844YXjtiSkMz74NubPHTcfVVFLXSCStbhvvpump | jq '.words.headline, .measures.gap'`
const CURL_DEEP = `curl -s -H "Authorization: Bearer $MBD_KEY" "${API}/ownership/<mint>?depth=50&view=likely"`
const CURL_BULK = `curl -s -H "Authorization: Bearer $MBD_KEY" "${API}/ownership?mints=<mint>,<mint>&at=15m"`
const CURL_SCHEMA = `curl -s ${API}/ownership/schema.json`
const MCP_CALL = `{"jsonrpc": "2.0", "id": 1, "method": "tools/call",
 "params": {"name": "ownership", "arguments": {"mint": "<mint>", "view": "likely"}}}`
const CLI = `mb ownership <mint> [--at 15m|1h|6h|graduation|<slot>] [--depth N] [--view strict|likely] [--json]`

export function OwnershipDocs() {
  return (
    <>
      <PageHeader
        title="Ownership map"
        note="Who really owns a token, and how concentrated it is: its holders joined into entities by what Solana shows, with the transaction behind every link. One documented model, ownership/1, that any system can ask for or recompute from chain data alone."
      />
      <Section title="What a map holds">
        <Facts
          rows={[
            ['Holders', 'Every account of the token at a slot, added up per owner. Pools and their vaults, bonding curves, burned tokens, lockers and accounts other programs own are labelled (each label says where it comes from) and set aside before anything is measured.'],
            ['Links', 'Typed facts joining two holders (or a holder and the creator), each with the transactions that show it and a strength: certain or likely.'],
            ['Entities', 'Holders joined by links, in two views: strict (certain links only) and likely (certain and likely), so you can see how much rests on inference.'],
            ['Measures', 'Over wallets and over each view’s entities, side by side: the largest 1, 5 and 10 shares of the supply, how many hold half of what people hold (the Nakamoto coefficient), the effective number of holders (1 / HHI), Gini, the gap between the largest wallet and the largest entity, and how much was analysed, traced and set aside.'],
            ['Snapshots', 'Every graduate at graduation, 15 minutes (its largest 20 holders traced), an hour and six hours (refreshes), each with what changed since (an entity selling, a split appearing); any token on demand.'],
            ['Words', 'A headline and notes, wallets shortened. Full addresses only in the machine fields: it is all public chain data, and a link is a fact about transactions, never about who anyone is.'],
          ]}
        />
      </Section>
      <Section title="The links" note="What joins two holders, and how sure it is.">
        <Facts
          rows={[
            [<C key="f">common_funder</C>, 'Certain: a holder’s first SOL came from another holder. Likely: two holders’ first SOL came from the same wallet within 72 hours.'],
            [<C key="t">token_transfer</C>, 'Certain: the token moved straight from one holder’s account to another’s. Likely: two holders got it from the same wallet.'],
            [<C key="p">fee_payer</C>, 'Certain: a holder paid the fee of another’s transaction with the token. Likely: one wallet paid both.'],
            [<C key="b">bundle</C>, 'Certain: two holders got the token in one transaction. Likely: they bought it in the same slot (not when more than 10 traced holders bought in it: a crowd of snipers).'],
            [<C key="s">split</C>, 'Likely: ten or more holders with the same balance within 0.1%, holding at least 1% of the supply together (one supply split into copies).'],
            [<C key="c">creator</C>, <span key="c2">Certain: the coin’s creator funded, sent the token to, paid for or bought in one transaction with a holder, or the holder did so for the creator. Likely: the same when the creator launched many coins (a launch service), and the creator buying in the same slot as a holder. The creator is always <C>a</C>; <C>how</C> says which way it went (<C>funded</C> or <C>funded_by</C>, <C>sent</C> or <C>sent_by</C>, <C>paid</C> or <C>paid_by</C>, <C>same_tx</C>, <C>same_slot</C>).</span>],
            ['No link through', 'A wallet whose latest 1,000 transactions came within an hour acts for many people (a relayer paying fees, an exchange): nothing is linked through it, and the map lists it with the stored answer that shows it.'],
          ]}
        />
      </Section>
      <Section title="Ask for one">
        <Code code={CURL_ONE} label="One token's map: public, reused for 10 minutes" />
        <Code code={CURL_DEEP} label="Deeper than 20 holders traced (up to 50): a developer key" />
        <Code code={CURL_BULK} label="Several tokens' stored maps at once: a developer key" />
        <Code code={CURL_SCHEMA} label="The JSON Schema" />
        <Facts
          rows={[
            [<C key="at">at</C>, <span key="at2"><C>graduation</C>, <C>15m</C>, <C>1h</C>, <C>6h</C> (a graduate’s stored snapshots), a slot (the latest stored at or before it: the chain can’t be read in the past), or <C>latest</C>.</span>],
            [<C key="d">depth</C>, 'The largest holders traced (default 20). Members of a split beyond three aren’t traced: their balances join them already.'],
            [<C key="v">view</C>, <span key="v2"><C>strict</C>, <C>likely</C> or <C>both</C> (default).</span>],
            ['Building', <span key="b2">A new map takes a few seconds and about 50 Solana reads. Meanwhile the answer is <C>202</C> with <C>{'{"state": "building", "retry_after": 5}'}</C>: ask again.</span>],
            ['Limits', 'Without a key: 3 new maps in 10 minutes per address and the site’s daily count; maps already built always answer. A developer key (or an agent key, mba_): its own daily count of new maps, and depth to 50. You are counted only for a map whose build starts.'],
            ['Caching', <span key="cc">Answers without a key are <C>Cache-Control: public</C>; answers to a key, and bulk reads, are <C>private</C>; every answer varies by <C>Authorization</C>.</span>],
            [<C key="c">check</C>, 'Each answer carries the coin check’s rule on the map: whether one entity holds 30% or more of the supply. An automated check, not a safety rating. Check a coin counts it only from a map built in the last 6 hours (or since its own read); an older map is shown with its age.'],
          ]}
        />
      </Section>
      <Section title="Elsewhere">
        <Facts
          rows={[
            ['MCP', <span key="m">The <C>ownership</C> tool at <C>{`${SITE}/mcp`}</C> (the same arguments; an agent key goes deeper).</span>],
            ['The feed', <span key="f"><C>ownership</C> events in <C>/api/v1/feed</C> for every graduate at 15 minutes, an hour and six hours: the measures, the largest entities and what changed.</span>],
            ['Ask the Brain', '“Who really owns this coin?”: the measures, the largest entities with the links joining them, and a bubble map.'],
            ['Command line', <C key="cli">{CLI}</C>],
          ]}
        />
        <Code code={MCP_CALL} label="MCP tools/call" />
      </Section>
      <Section title="Recompute it" note="Everything comes from Solana; another system can rebuild a map from the same reads.">
        <ol className="list-decimal space-y-1 pl-5">
          <li>
            Read the mint (supply, decimals) and every token account of it at a slot (owner and amount: <C>getProgramAccountsV2</C> with a memcmp on the mint at offset 0, or <C>getTokenLargestAccounts</C> and the accounts’ owners when that isn’t possible); add the accounts up per owner.
          </li>
          <li>Label owners from their own accounts: the coin’s bonding curve and pool, the incinerator, accounts owned by known pool and lock programs, any other program’s account, and any address off the ed25519 curve (no key signs for it). Set them aside.</li>
          <li>For the largest people (to the depth): the oldest transaction of each one’s token account (how it got the token, who paid) and of its wallet (who sent its first SOL), and the transactions two of their token accounts share.</li>
          <li>Make the links above; drop any through a wallet acting for many people. Join holders by certain links (strict) and by all links (likely).</li>
          <li>Measure: shares of the supply; Nakamoto and HHI over what people hold (the supply less what is set aside).</li>
        </ol>
        <p>
          Each map carries its parameters (<C>params</C>), the facts it used (each traced holder’s <C>funding</C> and <C>acquired</C>, the <C>shared</C> transactions) and the stored answers behind them (<C>reads.evidence</C>), so a result can be checked step by step.
        </p>
      </Section>
    </>
  )
}
