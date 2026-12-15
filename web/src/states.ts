// Plain words for what a view shows when it can't show data.

/** An API error as a person would say it: "/v1/universe: HTTP 502" becomes
 * "the brain had a problem answering (HTTP 502)". Messages the brain wrote
 * itself (no status code in them) pass through. */
export function plainError(err: string): string {
  const m = /HTTP (\d{3})/.exec(err)
  if (m) {
    const code = Number(m[1])
    if (code === 401 || code === 403) return 'the owner token was not accepted'
    if (code === 404) return 'the brain has no such thing (HTTP 404)'
    if (code >= 500) return `the brain had a problem answering (HTTP ${code})`
    return `the brain refused the request (HTTP ${code})`
  }
  if (/failed to fetch|networkerror|load failed|network/i.test(err)) return "the brain didn't answer; it may be restarting"
  return err
}

/** "Can't load the pools: the brain had a problem answering (HTTP 502). This page tries again by itself." */
export const cantLoad = (what: string, err: string) => `Can't load ${what}: ${plainError(err)}. This page tries again by itself.`
