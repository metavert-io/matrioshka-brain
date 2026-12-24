// bn.js ships no types; the SDK's amounts are bn.js numbers (staking.ts).
declare module 'bn.js' {
  const BN: new (value: string | number) => object
  export default BN
}
