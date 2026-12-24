// The Proofs page's line for an RPC the brain's Content-Security-Policy
// doesn't let the browser ask (rpcPolicy.ts): said plainly, before anything
// is sent, instead of a request the browser would block.
import { RPC_NOT_ALLOWED } from './rpcPolicy'

export function RpcNotAllowed() {
  return (
    <p data-k="rpc-not-allowed" role="status" className="text-sm text-muted">
      {RPC_NOT_ALLOWED}
    </p>
  )
}
