# Appendix D. Planned results

The tables and figures the [Results](wp:results) chapter will report, fixed before the data exist. Every table reports its rule, the audit interval, the verifier's level, endpoints and assurance state, and the coverage ladder beside every score.

| Table | What it reports |
|---|---|
| D1. Protocol | The assurance state and every violation code with its severity and count; the pin date. |
| D2. Claim statuses | Per rule, with the share of `void` first. |
| D3. Coverage | The coverage ladder per rule, overall and per epoch; members per skip reason; the reconciliation with the second enumeration. |
| D4. Timing | Seal delay, seal margin, cutoff to seal, origin to seal and verdict latency. |
| D5. Probability scores | For the producer and every baseline, on the paired set and on every eligible member: number scored, base rate, Brier and log scores and skill, the CORP decomposition, recalibration intercept and slope. |
| D6. Comparisons | F2, F3 and S1: mean paired loss difference with its interval, the Giacomini–White statistic, the Clark–West adjusted difference, and the bounds for unresolved outcomes. |
| D7. Label scores | For the verdict and the label baselines. |
| D8. Costs | SOL per epoch and per counted claim, RPC, storage, archive and evidence packages, LLM spend, and the cost of full and incremental audits. |

**Figures:**

- CORP reliability diagrams for G0 and G15 with consistency bands;
- distributions of seal margin with each rule's offset marked;
- per day: members, counted claims, the ladder's rate and the base rate;
- Brier skill by day for the producer and the baselines.
