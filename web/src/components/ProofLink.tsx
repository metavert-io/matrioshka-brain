/** A link to a record's proof (#/proofs/<record>): where anyone can check
 * that the record was committed on Solana when it says. `record` is a
 * journal seq, policy:<hash>, model:<hash>, memo:<id> or proposal:<id>. */
export function ProofLink({ record, label = 'proof', className = '' }: { record: string; label?: string; className?: string }) {
  return (
    <a
      href={`#/proofs/${record}`}
      data-proof={record}
      title="Check that this was committed on Solana when it says"
      className={`inline-flex min-h-8 items-center whitespace-nowrap text-xs ${className}`}
    >
      {label}
    </a>
  )
}
