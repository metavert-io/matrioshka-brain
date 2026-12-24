# Limitations and ethics

## Limitations

- **Selection remains possible, and visible.** The producer chooses its population, stage and rules; pledges and the ladder make the choices public, not good. Nothing shows that a producer ran no other logs, keys or models, and an evaluator who wants that must register the admissible producers in advance. `{{tag}}` has no Sybil resistance, and forecasts never logged are outside any verifier's view.
- **Trust in the chain and its readers.** Solana's finality is an assumption, and if anchors cannot land, claims go late. Every endpoint wrong in the same way defeats the checks; a signature authenticates a transaction, not an endpoint's balances or logs. Records older than a few days need archival history, such as [Old Faithful](https://old-faithful.net/).
- **Detection, not prevention.** Forks are found, not stopped; a compromised key can anchor false checkpoints until the producer notices, and a compromise declaration replaces part of the history with the producer's word, which the record shows.
- **The population is a decoder and the outcome is a predicate.** Neither is validated by agreement between verifiers running the same code.
- **No proof of the model, and no reproducibility of LLM outputs.** Sealing makes outputs auditable, not reproducible; configuration hashes in claims are statements about provenance.
- **The first minutes cannot be credited**, and pools that drained before their window opened are void, not successes.
- **One producer, one population, 28 days.** Pump.fun shifts between regimes ([Kamat 2026a](https://arxiv.org/abs/2607.02823)). The producer and the protocol come from the same author, which is why the analysis is registered and every number can be recomputed.

## Ethics

### Harm from public verdicts

A published `fail` about a thinly traded coin can move its market, harm the reputation of the people behind it, and fulfil itself. The producer uses neutral wording, never characterizes a person or says "scam" or "safe", and presents a claim as a forecast of a reserve predicate, not a judgement of conduct. A check "not checked" is never shown as passed, and a `pass` is never evidence of safety.

### Dual use

Knowing which checks a verdict runs lets launches be tuned to pass them, for example by spreading supply across fewer near-identical wallets than a split-supply check counts, and a passing record could then lure buyers. Per-check results are released in aggregate only, and the scored event is a reserve predicate that tuning a launch does not by itself change.

### Market conduct and the law

In 2022 the U.S. Securities and Exchange Commission charged promoters who bought stocks, urged their followers to buy, and sold without disclosure ([SEC 2022](https://www.sec.gov/news/press-release/2022-221)). SEC staff have stated that transactions in the types of meme coins their statement describes do not involve the offer and sale of securities; the statement has no legal force, does not extend to coins that do not match its description, and notes that fraud may be pursued by other agencies ([SEC 2025](https://www.sec.gov/newsroom/speeches-statements/staff-statement-meme-coins)). It does not settle the position of any particular token or conduct, including a token associated with this producer.

### Privacy

No wallet address appears in any leaf or released dataset ([Privacy and data](wp:privacy)). Whether the processing still involves personal data, who the controller is, the lawful basis, retention and whether an impact assessment is needed must be assessed by the operator before the study ([EDPB 2026](https://www.edpb.europa.eu/system/files/2026-07/edpb_guidelines_202502_blockchain_v2_en.pdf)); this whitepaper does not establish legal compliance.
