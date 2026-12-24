// Wallet Forensics' validation fixtures: the brain's own methods answers (`ownership/2`) with the latest
// validation pass, dumped by crates/service/tests/community_forensics_validation.rs (FORENSICS_DUMP=<dir>):
// a pass over a synthetic tape with planted operators and confounds (measured), and one over too little
// tape (not enough yet). Regenerate them with the test, never by hand.

/** The methods after a measured validation pass, as a visitor sees them (no wallets). */
export const methodsMeasured = {
  "behaviour": {
    "bar": "Behavioural links show publicly only with two independent kinds of evidence and at least 90% precision on the masked-funding test (wallets whose funding links are hidden: does behaviour alone find them?).",
    "public": false,
    "shown": false,
    "words": "Behavioural findings (wallets moving together) are being validated and aren't shown yet: they appear only once a published validation shows they are right at least 90% of the time with two independent kinds of evidence. Until then this page shows coverage, roles, trading facts and paper-trail links only."
  },
  "format": "ownership/2",
  "kind": "methods",
  "methods": [
    {
      "checked": "On synthetic tapes with no planted structure the method finds (almost) nothing; on planted pairs it finds them. On real wallets its error rate comes from the validation report: wallets joined by a paper trail, with every funding-derived input hidden, on later graduates than any fitting, by activity.",
      "does": "Counts the coins two wallets entered (or sold) within a few slots of each other in graduates' early windows, against what chance gives when each wallet's timing is shuffled only inside a small window around its own moment (narrow near the launch, wider later), and keeps pairs whose excess survives a false-discovery-rate control.",
      "error_rate": "measured 2026-12-22 (see each type)",
      "fails": "Bots reacting to the same public signal, copy-traders (tested for: a steady lead is reported as following, not moving together), and launch-time crowds (left out).",
      "measured_at": "2026-12-22T00:43:15Z",
      "method": "co_trading",
      "title": "Moving together (timing)",
      "types": [
        "co_entry",
        "co_exit",
        "follows"
      ]
    },
    {
      "checked": "Base rates are counted from the tape itself on every run.",
      "does": "Compares how transactions were built: who paid the fee, the address lookup tables used and who controls them, and the compute, tip and program settings, each with how many wallets use it (its base rate). Settings common to many wallets are a trading app's defaults (software), never a link.",
      "error_rate": "measured 2026-12-22 (see each type)",
      "fails": "Trading apps and bot templates share settings and tables; relayers pay fees for many users.",
      "measured_at": "2026-12-22T00:43:15Z",
      "method": "fingerprints",
      "title": "How trades were sent",
      "types": [
        "paid_for",
        "alt_authority",
        "shared_alt_authority",
        "same_settings",
        "shared_alt",
        "shared_payer"
      ]
    },
    {
      "checked": "Receivers paid by many wallets are left out; others are checked on chain (the relayer rule) before their links count as moderate.",
      "does": "Follows SOL and closed accounts' rent from the trades' transactions to their first destination; two wallets paying the same receiver are linked only if the receiver doesn't act for many people.",
      "error_rate": "not yet measured",
      "fails": "Exchanges collect from many customers; this isn't checked per exchange.",
      "measured_at": null,
      "method": "destinations",
      "title": "Where SOL went",
      "types": [
        "sent",
        "rent_to",
        "shared_destination"
      ]
    },
    {
      "checked": "The funding transaction is kept as evidence.",
      "does": "Each wallet's first incoming SOL, read once and kept (the ownership map's funders); a funder of many wallets makes no link.",
      "error_rate": "not yet measured",
      "fails": "Exchanges and faucets fund many unrelated wallets (left out by their count).",
      "measured_at": null,
      "method": "funding",
      "title": "Who sent the first SOL",
      "types": [
        "funded",
        "shared_funder"
      ]
    },
    {
      "checked": "As documented in ownership/1.",
      "does": "The links ownership/1 found between a coin's largest holders (funding, transfers, fee payers, one transaction or slot, split supplies), carried over with their transactions.",
      "error_rate": "not yet measured",
      "fails": "Same-slot buying and split balances are behaviour (coordination), not a paper trail.",
      "measured_at": null,
      "method": "ownership_map",
      "title": "The ownership map's links",
      "types": [
        "shared_sender",
        "same_tx",
        "same_slot",
        "split"
      ]
    },
    {
      "checked": "A collapse alarm watches for links joining most wallets into one component (the known failure of naive clustering).",
      "does": "Joins wallets into groups from moderate or strong links only: a core of wallets all linked to each other, then wallets linked to at least two of the core; groups never merge through one link, have a size cap, and carry a leave-one-out score (does the group hold if any one member, coin or transaction is left out).",
      "error_rate": "not yet measured",
      "fails": "A shared service missed by the hub checks can join unrelated wallets.",
      "measured_at": null,
      "method": "groups",
      "title": "Groups",
      "types": []
    }
  ],
  "name": "Wallet Forensics",
  "sources": [
    "solana"
  ],
  "summary": null,
  "types": [
    {
      "about": "one wallet sent the other its first SOL",
      "alternative": "anyone can send a wallet its first SOL: a friend, a payment, a giveaway",
      "channel": "ownership",
      "error_rate": {
        "moderate": {
          "value": null,
          "words": "not yet measured"
        },
        "strong": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "funding",
      "method": "funding",
      "strength": "strong, unless the funder first funded many wallets (then no link)",
      "strengths": [
        "strong",
        "moderate"
      ],
      "type": "funded"
    },
    {
      "about": "both wallets got their first SOL from the same third wallet within 72 hours",
      "alternative": "a small service or a person paying several people can fund wallets close together",
      "channel": "ownership",
      "error_rate": {
        "moderate": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "funding",
      "method": "funding",
      "strength": "moderate; a funder of many wallets (an exchange, a faucet) makes no link",
      "strengths": [
        "moderate"
      ],
      "type": "shared_funder"
    },
    {
      "about": "one wallet sent the other SOL or the coin",
      "alternative": "a payment, a gift or a trade settled between two people",
      "channel": "ownership",
      "error_rate": {
        "moderate": {
          "value": null,
          "words": "not yet measured"
        },
        "strong": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "transfer",
      "method": "destinations",
      "strength": "strong when the receiver gets from three wallets or fewer, else moderate",
      "strengths": [
        "strong",
        "moderate"
      ],
      "type": "sent"
    },
    {
      "about": "one wallet closed token accounts and sent their rent to the other",
      "alternative": "some trading apps send closed accounts' rent to their own fee wallet",
      "channel": "ownership",
      "error_rate": {
        "moderate": {
          "value": null,
          "words": "not yet measured"
        },
        "strong": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "transfer",
      "method": "destinations",
      "strength": "strong when the receiver gets from three wallets or fewer, else moderate",
      "strengths": [
        "strong",
        "moderate"
      ],
      "type": "rent_to"
    },
    {
      "about": "both wallets sent SOL or rent to the same third wallet",
      "alternative": "an exchange or a service can collect from several customers into one address",
      "channel": "ownership",
      "error_rate": {
        "moderate": {
          "value": null,
          "words": "not yet measured"
        },
        "weak": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "transfer",
      "method": "destinations",
      "strength": "moderate once the receiver is checked not to act for many people, weak until then",
      "strengths": [
        "moderate",
        "weak"
      ],
      "type": "shared_destination"
    },
    {
      "about": "both wallets first got the coin from the same third wallet",
      "alternative": "a distribution (an airdrop, a giveaway) sends the coin to many people",
      "channel": "ownership",
      "error_rate": {
        "moderate": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "transfer",
      "method": "ownership_map",
      "strength": "moderate",
      "strengths": [
        "moderate"
      ],
      "type": "shared_sender"
    },
    {
      "about": "one wallet paid the fee of the other's trade (both signed it)",
      "alternative": "a relayer or a trading service can pay its users' fees",
      "channel": "ownership",
      "error_rate": {
        "moderate": {
          "value": null,
          "words": "not yet measured"
        },
        "strong": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "co_signed",
      "method": "fingerprints",
      "strength": "strong when the payer paid for three traders or fewer, else moderate",
      "strengths": [
        "strong",
        "moderate"
      ],
      "type": "paid_for"
    },
    {
      "about": "both wallets got the coin in one transaction",
      "alternative": "a tool can put several people's trades in one transaction",
      "channel": "ownership",
      "error_rate": {
        "moderate": {
          "value": null,
          "words": "not yet measured"
        },
        "strong": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "co_signed",
      "method": "ownership_map",
      "strength": "strong",
      "strengths": [
        "strong",
        "moderate"
      ],
      "type": "same_tx"
    },
    {
      "about": "one wallet's trades use an address lookup table the other controls",
      "alternative": "a table's owner can share it with others (a bot service does for its users)",
      "channel": "ownership",
      "error_rate": {
        "moderate": {
          "value": null,
          "words": "not yet measured"
        },
        "strong": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "alt_authority",
      "method": "fingerprints",
      "strength": "strong when three payers or fewer use the table, else moderate",
      "strengths": [
        "strong",
        "moderate"
      ],
      "type": "alt_authority"
    },
    {
      "about": "both wallets' trades use lookup tables controlled by the same third wallet",
      "alternative": "a bot service makes tables for its users",
      "channel": "ownership",
      "error_rate": {
        "moderate": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "alt_authority",
      "method": "fingerprints",
      "strength": "moderate",
      "strengths": [
        "moderate"
      ],
      "type": "shared_alt_authority"
    },
    {
      "about": "both wallets entered the same coins within a few slots of each other, more often than chance allows",
      "alternative": "both may react to the same public signal (a launch, a listing, a post) with fast tools; timing shows coordination, never one owner",
      "channel": "coordination",
      "error_rate": {
        "moderate": {
          "base_rate": 0.0002742183490989029,
          "measured_at": "2026-12-22T00:43:15Z",
          "n": 62,
          "precision": 0.8772089157361337,
          "value": 0.12279108426386631,
          "words": "at most 12.3% wrong in validation (62 pairs, measured 2026-12-22)"
        },
        "strong": {
          "base_rate": 0.0002742183490989029,
          "measured_at": "2026-12-22T00:43:15Z",
          "n": 432,
          "precision": 0.925902145724691,
          "value": 0.07409785427530902,
          "words": "at most 7.4% wrong in validation (432 pairs, measured 2026-12-22)"
        },
        "weak": {
          "base_rate": 0.000257541988639719,
          "measured_at": "2026-12-22T00:43:15Z",
          "n": 435,
          "precision": 0.0,
          "value": 1.0,
          "words": "at most 100.0% wrong in validation (435 pairs, measured 2026-12-22)"
        }
      },
      "family": "timing",
      "method": "co_trading",
      "strength": "by the false-discovery-adjusted chance (q): strong at q ≤ 0.001 with 10 coins or more, moderate at q ≤ 0.01, weak up to the run's level; weak at most when both use the same trading software",
      "strengths": [
        "strong",
        "moderate",
        "weak"
      ],
      "type": "co_entry"
    },
    {
      "about": "both wallets sold the same coins within a few slots of each other, more often than chance allows",
      "alternative": "both may sell on the same price move or the same alert",
      "channel": "coordination",
      "error_rate": {
        "moderate": {
          "value": null,
          "words": "not yet measured"
        },
        "strong": {
          "value": null,
          "words": "not yet measured"
        },
        "weak": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "timing",
      "method": "co_trading",
      "strength": "as co_entry",
      "strengths": [
        "strong",
        "moderate",
        "weak"
      ],
      "type": "co_exit"
    },
    {
      "about": "one wallet entered the same coins a steady few slots after the other",
      "alternative": "a copy-trading bot following a wallet it doesn't own",
      "channel": "coordination",
      "error_rate": {
        "weak": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "timing",
      "method": "co_trading",
      "strength": "weak",
      "strengths": [
        "weak"
      ],
      "type": "follows"
    },
    {
      "about": "both wallets bought the coin in the same slot",
      "alternative": "busy slots put unrelated buys together, and snipers buy every launch at once",
      "channel": "coordination",
      "error_rate": {
        "weak": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "timing",
      "method": "ownership_map",
      "strength": "weak",
      "strengths": [
        "weak"
      ],
      "type": "same_slot"
    },
    {
      "about": "both wallets' trades were sent with the same uncommon settings (compute limit and price, tip, programs, how token accounts were opened)",
      "alternative": "wallets set up with the same trading software and the same custom settings",
      "channel": "coordination",
      "error_rate": {
        "moderate": {
          "base_rate": 0.0002742183490989029,
          "measured_at": "2026-12-22T00:43:15Z",
          "n": 500,
          "precision": 0.9306744518663148,
          "value": 0.06932554813368519,
          "words": "at most 6.9% wrong in validation (500 pairs, measured 2026-12-22)"
        },
        "weak": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "settings",
      "method": "fingerprints",
      "strength": "moderate when three payers or fewer use the combination, weak up to the software threshold; common combinations are software, not links",
      "strengths": [
        "moderate",
        "weak"
      ],
      "type": "same_settings"
    },
    {
      "about": "both wallets' trades use the same address lookup table, whose controller isn't linked",
      "alternative": "a shared lookup table usually means shared trading software",
      "channel": "coordination",
      "error_rate": {
        "moderate": {
          "value": null,
          "words": "not yet measured"
        },
        "weak": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "settings",
      "method": "fingerprints",
      "strength": "moderate when three payers or fewer use it, else weak",
      "strengths": [
        "moderate",
        "weak"
      ],
      "type": "shared_alt"
    },
    {
      "about": "the same third wallet paid the fees of both wallets' trades",
      "alternative": "a relayer or a trading service can pay fees for its users",
      "channel": "coordination",
      "error_rate": {
        "weak": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "settings",
      "method": "fingerprints",
      "strength": "weak",
      "strengths": [
        "weak"
      ],
      "type": "shared_payer"
    },
    {
      "about": "both wallets hold the same amount, part of a supply split into copies",
      "alternative": "some tools split one buy into equal parts for anyone",
      "channel": "coordination",
      "error_rate": {
        "weak": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "holdings",
      "method": "ownership_map",
      "strength": "weak",
      "strengths": [
        "weak"
      ],
      "type": "split"
    }
  ],
  "validated": true,
  "validation": {
    "cells": [
      {
        "enough": true,
        "flagged": 432,
        "labelled_precision": 0.939815,
        "passed": true,
        "precision": 0.925902,
        "recall": 0.861996,
        "recall_co_signed": 0.860058,
        "recall_funding_route": 0.864198,
        "strength": "strong",
        "type": "co_entry"
      },
      {
        "enough": true,
        "flagged": 62,
        "labelled_precision": 0.951613,
        "passed": false,
        "precision": 0.877209,
        "recall": 0.125265,
        "recall_co_signed": 0.12828,
        "recall_funding_route": 0.120988,
        "strength": "moderate",
        "type": "co_entry"
      },
      {
        "enough": true,
        "flagged": 435,
        "labelled_precision": 0.0,
        "passed": false,
        "precision": 0.0,
        "recall": 0.0,
        "recall_co_signed": 0.0,
        "recall_funding_route": 0.0,
        "strength": "weak",
        "type": "co_entry"
      },
      {
        "enough": false,
        "flagged": 0,
        "labelled_precision": 0.0,
        "passed": false,
        "precision": 0.0,
        "recall": 0.0,
        "recall_co_signed": 0.0,
        "recall_funding_route": 0.0,
        "strength": "strong",
        "type": "co_exit"
      },
      {
        "enough": false,
        "flagged": 0,
        "labelled_precision": 0.0,
        "passed": false,
        "precision": 0.0,
        "recall": 0.0,
        "recall_co_signed": 0.0,
        "recall_funding_route": 0.0,
        "strength": "moderate",
        "type": "co_exit"
      },
      {
        "enough": false,
        "flagged": 0,
        "labelled_precision": 0.0,
        "passed": false,
        "precision": 0.0,
        "recall": 0.0,
        "recall_co_signed": 0.0,
        "recall_funding_route": 0.0,
        "strength": "weak",
        "type": "co_exit"
      },
      {
        "enough": false,
        "flagged": 30,
        "labelled_precision": 0.0,
        "passed": false,
        "precision": 0.0,
        "recall": 0.0,
        "recall_co_signed": 0.0,
        "recall_funding_route": 0.0,
        "strength": "weak",
        "type": "follows"
      },
      {
        "enough": false,
        "flagged": 0,
        "labelled_precision": 0.0,
        "passed": false,
        "precision": 0.0,
        "recall": 0.0,
        "recall_co_signed": 0.0,
        "recall_funding_route": 0.0,
        "strength": "weak",
        "type": "same_slot"
      },
      {
        "enough": true,
        "flagged": 500,
        "labelled_precision": 0.942,
        "passed": true,
        "precision": 0.930674,
        "recall": 1.0,
        "recall_co_signed": 1.0,
        "recall_funding_route": 1.0,
        "strength": "moderate",
        "type": "same_settings"
      },
      {
        "enough": false,
        "flagged": 0,
        "labelled_precision": 0.0,
        "passed": false,
        "precision": 0.0,
        "recall": 0.0,
        "recall_co_signed": 0.0,
        "recall_funding_route": 0.0,
        "strength": "weak",
        "type": "same_settings"
      },
      {
        "enough": false,
        "flagged": 0,
        "labelled_precision": 0.0,
        "passed": false,
        "precision": 0.0,
        "recall": 0.0,
        "recall_co_signed": 0.0,
        "recall_funding_route": 0.0,
        "strength": "moderate",
        "type": "shared_alt"
      },
      {
        "enough": false,
        "flagged": 0,
        "labelled_precision": 0.0,
        "passed": false,
        "precision": 0.0,
        "recall": 0.0,
        "recall_co_signed": 0.0,
        "recall_funding_route": 0.0,
        "strength": "weak",
        "type": "shared_alt"
      },
      {
        "enough": false,
        "flagged": 0,
        "labelled_precision": 0.0,
        "passed": false,
        "precision": 0.0,
        "recall": 0.0,
        "recall_co_signed": 0.0,
        "recall_funding_route": 0.0,
        "strength": "weak",
        "type": "shared_payer"
      },
      {
        "enough": false,
        "flagged": 0,
        "labelled_precision": 0.0,
        "passed": false,
        "precision": 0.0,
        "recall": 0.0,
        "recall_co_signed": 0.0,
        "recall_funding_route": 0.0,
        "strength": "weak",
        "type": "split"
      }
    ],
    "data": {
      "coins_cut": 0,
      "days": 19.94,
      "from": 1800000000,
      "from_at": "2027-01-15T08:00:00Z",
      "graduates": {
        "all": 320,
        "earlier_half": 160,
        "later_half": 160
      },
      "missing_windows": 0,
      "paper_trail_pairs": {
        "by_type": {
          "funded": 810,
          "paid_for": 343,
          "shared_funder": 405
        },
        "later_half_traders": {
          "any": 471,
          "both": 277,
          "co_signed": 343,
          "funding_route": 405
        },
        "whole_tape": 1281
      },
      "population_pairs": [
        1135575,
        683662,
        9576,
        15
      ],
      "split": 1800864000,
      "split_at": "2027-01-25T08:00:00Z",
      "strata_from_coins": [
        0,
        10,
        30,
        100
      ],
      "swaps_later_half": 26628,
      "to": 1801722600,
      "to_at": "2027-02-04T06:30:00Z",
      "traders_later_half": 1913
    },
    "evidence": "2ca38dcf2c9677c4753f48176fc1a5ca167df4963597069d480c2fcde2d856bb",
    "failures": {
      "flagged_without_paper_trail": {
        "co_entry/moderate": [
          {
            "base_rate": null,
            "coins_both_entered": 9,
            "expected": 1.353516,
            "q": 0.000383,
            "shared_coins": 9,
            "stratum": 0,
            "strength": "moderate",
            "support": 9,
            "type": "co_entry"
          },
          {
            "base_rate": null,
            "coins_both_entered": 9,
            "expected": 1.353516,
            "q": 0.000383,
            "shared_coins": 9,
            "stratum": 0,
            "strength": "moderate",
            "support": 9,
            "type": "co_entry"
          },
          {
            "base_rate": null,
            "coins_both_entered": 7,
            "expected": 1.052734,
            "q": 0.008904,
            "shared_coins": 7,
            "stratum": 0,
            "strength": "moderate",
            "support": 7,
            "type": "co_entry"
          }
        ],
        "co_entry/strong": [
          {
            "base_rate": null,
            "coins_both_entered": 16,
            "expected": 2.40625,
            "q": 0.0,
            "shared_coins": 16,
            "stratum": 1,
            "strength": "strong",
            "support": 16,
            "type": "co_entry"
          },
          {
            "base_rate": null,
            "coins_both_entered": 14,
            "expected": 2.105469,
            "q": 0.0,
            "shared_coins": 14,
            "stratum": 1,
            "strength": "strong",
            "support": 14,
            "type": "co_entry"
          },
          {
            "base_rate": null,
            "coins_both_entered": 14,
            "expected": 2.105469,
            "q": 0.0,
            "shared_coins": 14,
            "stratum": 1,
            "strength": "strong",
            "support": 14,
            "type": "co_entry"
          },
          {
            "base_rate": null,
            "coins_both_entered": 14,
            "expected": 2.105469,
            "q": 0.0,
            "shared_coins": 14,
            "stratum": 1,
            "strength": "strong",
            "support": 14,
            "type": "co_entry"
          },
          {
            "base_rate": null,
            "coins_both_entered": 14,
            "expected": 2.105469,
            "q": 0.0,
            "shared_coins": 14,
            "stratum": 1,
            "strength": "strong",
            "support": 14,
            "type": "co_entry"
          }
        ],
        "co_entry/weak": [
          {
            "base_rate": null,
            "coins_both_entered": 38,
            "expected": 4.8125,
            "q": 0.0,
            "shared_coins": 32,
            "stratum": 2,
            "strength": "weak",
            "support": 32,
            "type": "co_entry"
          },
          {
            "base_rate": null,
            "coins_both_entered": 39,
            "expected": 4.8125,
            "q": 0.0,
            "shared_coins": 32,
            "stratum": 2,
            "strength": "weak",
            "support": 32,
            "type": "co_entry"
          },
          {
            "base_rate": null,
            "coins_both_entered": 40,
            "expected": 4.8125,
            "q": 0.0,
            "shared_coins": 32,
            "stratum": 2,
            "strength": "weak",
            "support": 32,
            "type": "co_entry"
          },
          {
            "base_rate": null,
            "coins_both_entered": 40,
            "expected": 4.8125,
            "q": 0.0,
            "shared_coins": 32,
            "stratum": 2,
            "strength": "weak",
            "support": 32,
            "type": "co_entry"
          },
          {
            "base_rate": null,
            "coins_both_entered": 40,
            "expected": 4.8125,
            "q": 0.0,
            "shared_coins": 32,
            "stratum": 2,
            "strength": "weak",
            "support": 32,
            "type": "co_entry"
          }
        ],
        "follows/weak": [
          {
            "base_rate": null,
            "coins_both_entered": 44,
            "expected": 4.782573,
            "q": 0.0,
            "shared_coins": 35,
            "stratum": 2,
            "strength": "weak",
            "support": 35,
            "type": "follows"
          },
          {
            "base_rate": null,
            "coins_both_entered": 41,
            "expected": 4.512362,
            "q": 0.0,
            "shared_coins": 34,
            "stratum": 2,
            "strength": "weak",
            "support": 34,
            "type": "follows"
          },
          {
            "base_rate": null,
            "coins_both_entered": 42,
            "expected": 4.512362,
            "q": 0.0,
            "shared_coins": 34,
            "stratum": 2,
            "strength": "weak",
            "support": 34,
            "type": "follows"
          },
          {
            "base_rate": null,
            "coins_both_entered": 42,
            "expected": 4.512362,
            "q": 0.0,
            "shared_coins": 34,
            "stratum": 2,
            "strength": "weak",
            "support": 34,
            "type": "follows"
          },
          {
            "base_rate": null,
            "coins_both_entered": 43,
            "expected": 4.512362,
            "q": 0.0,
            "shared_coins": 34,
            "stratum": 2,
            "strength": "weak",
            "support": 34,
            "type": "follows"
          }
        ],
        "same_settings/moderate": [
          {
            "base_rate": 2,
            "coins_both_entered": 10,
            "expected": null,
            "q": null,
            "shared_coins": null,
            "stratum": 1,
            "strength": "moderate",
            "support": null,
            "type": "same_settings"
          },
          {
            "base_rate": 2,
            "coins_both_entered": 14,
            "expected": null,
            "q": null,
            "shared_coins": null,
            "stratum": 1,
            "strength": "moderate",
            "support": null,
            "type": "same_settings"
          },
          {
            "base_rate": 2,
            "coins_both_entered": 13,
            "expected": null,
            "q": null,
            "shared_coins": null,
            "stratum": 1,
            "strength": "moderate",
            "support": null,
            "type": "same_settings"
          },
          {
            "base_rate": 2,
            "coins_both_entered": 13,
            "expected": null,
            "q": null,
            "shared_coins": null,
            "stratum": 1,
            "strength": "moderate",
            "support": null,
            "type": "same_settings"
          },
          {
            "base_rate": 2,
            "coins_both_entered": 13,
            "expected": null,
            "q": null,
            "shared_coins": null,
            "stratum": 1,
            "strength": "moderate",
            "support": null,
            "type": "same_settings"
          }
        ]
      },
      "missed": []
    },
    "from": "2027-01-15T08:00:00Z",
    "headline": "Measured 4 behavioural link types and strengths on 160 later graduates; 2 reach 90% precision at the deployed base rate (the lower end of the 95% interval).",
    "id": 1,
    "independence": [
      {
        "families": "settings+timing",
        "flagged": {
          "settings": 500,
          "timing": 959
        },
        "max_lift": 3.0,
        "positives": {
          "both": 465,
          "expected_if_independent": 465.0,
          "lift": 1.0
        },
        "unlabelled": {
          "allowance": 49.4,
          "both": 29,
          "excess": 0.0,
          "expected_if_independent": 0.000997,
          "lift": 0.0,
          "p_above_max_lift": 1.0,
          "related_without_trail": 30.109683
        },
        "verdict": "independent"
      },
      {
        "families": "holdings+timing",
        "flagged": {
          "holdings": 0,
          "timing": 959
        },
        "max_lift": 3.0,
        "positives": {
          "both": 0,
          "expected_if_independent": 0.0,
          "lift": null
        },
        "unlabelled": {
          "allowance": 0.0,
          "both": 0,
          "excess": 0.0,
          "expected_if_independent": 0.0,
          "lift": null,
          "p_above_max_lift": 1.0,
          "related_without_trail": 0.0
        },
        "verdict": "not_enough"
      },
      {
        "families": "holdings+settings",
        "flagged": {
          "holdings": 0,
          "settings": 500
        },
        "max_lift": 3.0,
        "positives": {
          "both": 0,
          "expected_if_independent": 0.0,
          "lift": null
        },
        "unlabelled": {
          "allowance": 0.0,
          "both": 0,
          "excess": 0.0,
          "expected_if_independent": 0.0,
          "lift": null,
          "p_above_max_lift": 1.0,
          "related_without_trail": 0.0
        },
        "verdict": "not_enough"
      }
    ],
    "independent": [
      "settings+timing"
    ],
    "label_frequency": "About 94% of related pairs carry a paper trail (from the two routes' overlap: 277 of 343 co-signed pairs also have a funding-route trail); the precision is corrected for the related pairs without one.",
    "links": {
      "json": "/api/community/forensics/validation",
      "markdown": "/api/community/forensics/validation.md"
    },
    "measured_at": "2026-12-22T00:43:15Z",
    "minimums": {
      "bar": 0.9,
      "flagged_pairs_per_cell": 50,
      "flagged_pairs_per_family": 50,
      "later_half_graduates": 150,
      "model_auc_low": 0.8,
      "model_calibration_error": 0.05,
      "paper_trail_pairs": 50,
      "route_overlap_for_label_frequency": 20,
      "route_positives_for_recall": 20,
      "tape_days": 7.0,
      "training_positives": 100
    },
    "model": {
      "auc": null,
      "calibration_error": null,
      "export": {
        "eval_positives": 471,
        "eval_positives_also_in_fit": 471,
        "fit_positives": 471,
        "needs_fit_positives": 100,
        "rows": 19782,
        "written": true
      },
      "hash": null,
      "name": null,
      "passed": false,
      "reasons": null
    },
    "notes": [
      "Positives are pairs with a paper trail; behaviour is computed with every funding-derived input hidden, on the later half of the tape, and checked against them.",
      "Pairs without a paper trail are unlabelled, not unrelated: the labelled precision is a lower bound, corrected by the share of related pairs a paper trail shows when the two routes allow estimating it.",
      "Every written rate is the lower end of its 95% interval."
    ],
    "passed": [
      "co_entry/strong",
      "same_settings/moderate"
    ],
    "reasons": null,
    "split": "2027-01-25T08:00:00Z",
    "state": "measured",
    "suite": "validation/1",
    "to": "2027-02-04T06:30:00Z",
    "trigger": "owner",
    "two_families": {
      "flagged": 494,
      "labelled_precision": 0.941296
    }
  },
  "words": {
    "headline": "Wallet Forensics reads every graduate's first minutes of trading and asks which wallets are joined by a paper trail and which only move together.",
    "notes": [
      "Moving together is coordination, not ownership: wallets that act at the same moments may be run by different people using the same tools or reacting to the same signal. One owner is said only when a paper trail (funding, transfers, transactions signed together, a lookup table one controls) backs it.",
      "Facts from Solana only: no identities, no judgement of why anyone traded, no rankings of wallets, no alerts that follow a wallet."
    ]
  }
}

/** The methods after a pass over too little tape: not enough yet, nothing written. */
export const methodsNotEnough = {
  "behaviour": {
    "bar": "Behavioural links show publicly only with two independent kinds of evidence and at least 90% precision on the masked-funding test (wallets whose funding links are hidden: does behaviour alone find them?).",
    "public": false,
    "shown": false,
    "words": "Behavioural findings (wallets moving together) are being validated and aren't shown yet: they appear only once a published validation shows they are right at least 90% of the time with two independent kinds of evidence. Until then this page shows coverage, roles, trading facts and paper-trail links only."
  },
  "format": "ownership/2",
  "kind": "methods",
  "methods": [
    {
      "checked": "On synthetic tapes with no planted structure the method finds (almost) nothing; on planted pairs it finds them. On real wallets its error rate comes from the validation report: wallets joined by a paper trail, with every funding-derived input hidden, on later graduates than any fitting, by activity.",
      "does": "Counts the coins two wallets entered (or sold) within a few slots of each other in graduates' early windows, against what chance gives when each wallet's timing is shuffled only inside a small window around its own moment (narrow near the launch, wider later), and keeps pairs whose excess survives a false-discovery-rate control.",
      "error_rate": "not yet measured",
      "fails": "Bots reacting to the same public signal, copy-traders (tested for: a steady lead is reported as following, not moving together), and launch-time crowds (left out).",
      "measured_at": null,
      "method": "co_trading",
      "title": "Moving together (timing)",
      "types": [
        "co_entry",
        "co_exit",
        "follows"
      ]
    },
    {
      "checked": "Base rates are counted from the tape itself on every run.",
      "does": "Compares how transactions were built: who paid the fee, the address lookup tables used and who controls them, and the compute, tip and program settings, each with how many wallets use it (its base rate). Settings common to many wallets are a trading app's defaults (software), never a link.",
      "error_rate": "not yet measured",
      "fails": "Trading apps and bot templates share settings and tables; relayers pay fees for many users.",
      "measured_at": null,
      "method": "fingerprints",
      "title": "How trades were sent",
      "types": [
        "paid_for",
        "alt_authority",
        "shared_alt_authority",
        "same_settings",
        "shared_alt",
        "shared_payer"
      ]
    },
    {
      "checked": "Receivers paid by many wallets are left out; others are checked on chain (the relayer rule) before their links count as moderate.",
      "does": "Follows SOL and closed accounts' rent from the trades' transactions to their first destination; two wallets paying the same receiver are linked only if the receiver doesn't act for many people.",
      "error_rate": "not yet measured",
      "fails": "Exchanges collect from many customers; this isn't checked per exchange.",
      "measured_at": null,
      "method": "destinations",
      "title": "Where SOL went",
      "types": [
        "sent",
        "rent_to",
        "shared_destination"
      ]
    },
    {
      "checked": "The funding transaction is kept as evidence.",
      "does": "Each wallet's first incoming SOL, read once and kept (the ownership map's funders); a funder of many wallets makes no link.",
      "error_rate": "not yet measured",
      "fails": "Exchanges and faucets fund many unrelated wallets (left out by their count).",
      "measured_at": null,
      "method": "funding",
      "title": "Who sent the first SOL",
      "types": [
        "funded",
        "shared_funder"
      ]
    },
    {
      "checked": "As documented in ownership/1.",
      "does": "The links ownership/1 found between a coin's largest holders (funding, transfers, fee payers, one transaction or slot, split supplies), carried over with their transactions.",
      "error_rate": "not yet measured",
      "fails": "Same-slot buying and split balances are behaviour (coordination), not a paper trail.",
      "measured_at": null,
      "method": "ownership_map",
      "title": "The ownership map's links",
      "types": [
        "shared_sender",
        "same_tx",
        "same_slot",
        "split"
      ]
    },
    {
      "checked": "A collapse alarm watches for links joining most wallets into one component (the known failure of naive clustering).",
      "does": "Joins wallets into groups from moderate or strong links only: a core of wallets all linked to each other, then wallets linked to at least two of the core; groups never merge through one link, have a size cap, and carry a leave-one-out score (does the group hold if any one member, coin or transaction is left out).",
      "error_rate": "not yet measured",
      "fails": "A shared service missed by the hub checks can join unrelated wallets.",
      "measured_at": null,
      "method": "groups",
      "title": "Groups",
      "types": []
    }
  ],
  "name": "Wallet Forensics",
  "sources": [
    "solana"
  ],
  "summary": null,
  "types": [
    {
      "about": "one wallet sent the other its first SOL",
      "alternative": "anyone can send a wallet its first SOL: a friend, a payment, a giveaway",
      "channel": "ownership",
      "error_rate": {
        "moderate": {
          "value": null,
          "words": "not yet measured"
        },
        "strong": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "funding",
      "method": "funding",
      "strength": "strong, unless the funder first funded many wallets (then no link)",
      "strengths": [
        "strong",
        "moderate"
      ],
      "type": "funded"
    },
    {
      "about": "both wallets got their first SOL from the same third wallet within 72 hours",
      "alternative": "a small service or a person paying several people can fund wallets close together",
      "channel": "ownership",
      "error_rate": {
        "moderate": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "funding",
      "method": "funding",
      "strength": "moderate; a funder of many wallets (an exchange, a faucet) makes no link",
      "strengths": [
        "moderate"
      ],
      "type": "shared_funder"
    },
    {
      "about": "one wallet sent the other SOL or the coin",
      "alternative": "a payment, a gift or a trade settled between two people",
      "channel": "ownership",
      "error_rate": {
        "moderate": {
          "value": null,
          "words": "not yet measured"
        },
        "strong": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "transfer",
      "method": "destinations",
      "strength": "strong when the receiver gets from three wallets or fewer, else moderate",
      "strengths": [
        "strong",
        "moderate"
      ],
      "type": "sent"
    },
    {
      "about": "one wallet closed token accounts and sent their rent to the other",
      "alternative": "some trading apps send closed accounts' rent to their own fee wallet",
      "channel": "ownership",
      "error_rate": {
        "moderate": {
          "value": null,
          "words": "not yet measured"
        },
        "strong": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "transfer",
      "method": "destinations",
      "strength": "strong when the receiver gets from three wallets or fewer, else moderate",
      "strengths": [
        "strong",
        "moderate"
      ],
      "type": "rent_to"
    },
    {
      "about": "both wallets sent SOL or rent to the same third wallet",
      "alternative": "an exchange or a service can collect from several customers into one address",
      "channel": "ownership",
      "error_rate": {
        "moderate": {
          "value": null,
          "words": "not yet measured"
        },
        "weak": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "transfer",
      "method": "destinations",
      "strength": "moderate once the receiver is checked not to act for many people, weak until then",
      "strengths": [
        "moderate",
        "weak"
      ],
      "type": "shared_destination"
    },
    {
      "about": "both wallets first got the coin from the same third wallet",
      "alternative": "a distribution (an airdrop, a giveaway) sends the coin to many people",
      "channel": "ownership",
      "error_rate": {
        "moderate": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "transfer",
      "method": "ownership_map",
      "strength": "moderate",
      "strengths": [
        "moderate"
      ],
      "type": "shared_sender"
    },
    {
      "about": "one wallet paid the fee of the other's trade (both signed it)",
      "alternative": "a relayer or a trading service can pay its users' fees",
      "channel": "ownership",
      "error_rate": {
        "moderate": {
          "value": null,
          "words": "not yet measured"
        },
        "strong": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "co_signed",
      "method": "fingerprints",
      "strength": "strong when the payer paid for three traders or fewer, else moderate",
      "strengths": [
        "strong",
        "moderate"
      ],
      "type": "paid_for"
    },
    {
      "about": "both wallets got the coin in one transaction",
      "alternative": "a tool can put several people's trades in one transaction",
      "channel": "ownership",
      "error_rate": {
        "moderate": {
          "value": null,
          "words": "not yet measured"
        },
        "strong": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "co_signed",
      "method": "ownership_map",
      "strength": "strong",
      "strengths": [
        "strong",
        "moderate"
      ],
      "type": "same_tx"
    },
    {
      "about": "one wallet's trades use an address lookup table the other controls",
      "alternative": "a table's owner can share it with others (a bot service does for its users)",
      "channel": "ownership",
      "error_rate": {
        "moderate": {
          "value": null,
          "words": "not yet measured"
        },
        "strong": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "alt_authority",
      "method": "fingerprints",
      "strength": "strong when three payers or fewer use the table, else moderate",
      "strengths": [
        "strong",
        "moderate"
      ],
      "type": "alt_authority"
    },
    {
      "about": "both wallets' trades use lookup tables controlled by the same third wallet",
      "alternative": "a bot service makes tables for its users",
      "channel": "ownership",
      "error_rate": {
        "moderate": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "alt_authority",
      "method": "fingerprints",
      "strength": "moderate",
      "strengths": [
        "moderate"
      ],
      "type": "shared_alt_authority"
    },
    {
      "about": "both wallets entered the same coins within a few slots of each other, more often than chance allows",
      "alternative": "both may react to the same public signal (a launch, a listing, a post) with fast tools; timing shows coordination, never one owner",
      "channel": "coordination",
      "error_rate": {
        "moderate": {
          "value": null,
          "words": "not yet measured"
        },
        "strong": {
          "value": null,
          "words": "not yet measured"
        },
        "weak": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "timing",
      "method": "co_trading",
      "strength": "by the false-discovery-adjusted chance (q): strong at q ≤ 0.001 with 10 coins or more, moderate at q ≤ 0.01, weak up to the run's level; weak at most when both use the same trading software",
      "strengths": [
        "strong",
        "moderate",
        "weak"
      ],
      "type": "co_entry"
    },
    {
      "about": "both wallets sold the same coins within a few slots of each other, more often than chance allows",
      "alternative": "both may sell on the same price move or the same alert",
      "channel": "coordination",
      "error_rate": {
        "moderate": {
          "value": null,
          "words": "not yet measured"
        },
        "strong": {
          "value": null,
          "words": "not yet measured"
        },
        "weak": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "timing",
      "method": "co_trading",
      "strength": "as co_entry",
      "strengths": [
        "strong",
        "moderate",
        "weak"
      ],
      "type": "co_exit"
    },
    {
      "about": "one wallet entered the same coins a steady few slots after the other",
      "alternative": "a copy-trading bot following a wallet it doesn't own",
      "channel": "coordination",
      "error_rate": {
        "weak": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "timing",
      "method": "co_trading",
      "strength": "weak",
      "strengths": [
        "weak"
      ],
      "type": "follows"
    },
    {
      "about": "both wallets bought the coin in the same slot",
      "alternative": "busy slots put unrelated buys together, and snipers buy every launch at once",
      "channel": "coordination",
      "error_rate": {
        "weak": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "timing",
      "method": "ownership_map",
      "strength": "weak",
      "strengths": [
        "weak"
      ],
      "type": "same_slot"
    },
    {
      "about": "both wallets' trades were sent with the same uncommon settings (compute limit and price, tip, programs, how token accounts were opened)",
      "alternative": "wallets set up with the same trading software and the same custom settings",
      "channel": "coordination",
      "error_rate": {
        "moderate": {
          "value": null,
          "words": "not yet measured"
        },
        "weak": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "settings",
      "method": "fingerprints",
      "strength": "moderate when three payers or fewer use the combination, weak up to the software threshold; common combinations are software, not links",
      "strengths": [
        "moderate",
        "weak"
      ],
      "type": "same_settings"
    },
    {
      "about": "both wallets' trades use the same address lookup table, whose controller isn't linked",
      "alternative": "a shared lookup table usually means shared trading software",
      "channel": "coordination",
      "error_rate": {
        "moderate": {
          "value": null,
          "words": "not yet measured"
        },
        "weak": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "settings",
      "method": "fingerprints",
      "strength": "moderate when three payers or fewer use it, else weak",
      "strengths": [
        "moderate",
        "weak"
      ],
      "type": "shared_alt"
    },
    {
      "about": "the same third wallet paid the fees of both wallets' trades",
      "alternative": "a relayer or a trading service can pay fees for its users",
      "channel": "coordination",
      "error_rate": {
        "weak": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "settings",
      "method": "fingerprints",
      "strength": "weak",
      "strengths": [
        "weak"
      ],
      "type": "shared_payer"
    },
    {
      "about": "both wallets hold the same amount, part of a supply split into copies",
      "alternative": "some tools split one buy into equal parts for anyone",
      "channel": "coordination",
      "error_rate": {
        "weak": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "holdings",
      "method": "ownership_map",
      "strength": "weak",
      "strengths": [
        "weak"
      ],
      "type": "split"
    }
  ],
  "validated": false,
  "validation": {
    "cells": [],
    "data": {
      "coins_cut": 0,
      "days": 0.0,
      "from": null,
      "graduates": {
        "all": 0,
        "earlier_half": 0,
        "later_half": 0
      },
      "missing_windows": 0,
      "paper_trail_pairs": {
        "by_type": {},
        "later_half_traders": {
          "any": 0,
          "both": 0,
          "co_signed": 0,
          "funding_route": 0
        },
        "whole_tape": 0
      },
      "population_pairs": [
        0,
        0,
        0,
        0
      ],
      "split": null,
      "strata_from_coins": [
        0,
        10,
        30,
        100
      ],
      "swaps_later_half": 0,
      "to": null,
      "traders_later_half": 0
    },
    "evidence": "3ff035de73e2543560bfdf9a04e298435be01dc31a048dbe30ecf8880d97f629",
    "failures": null,
    "from": null,
    "headline": "Not enough yet: the tape hasn't collected enough graduates and paper-trail pairs to measure the behavioural links. Nothing was written; behavioural links stay internal.",
    "id": 1,
    "independence": null,
    "independent": [],
    "label_frequency": null,
    "links": {
      "json": "/api/community/forensics/validation",
      "markdown": "/api/community/forensics/validation.md"
    },
    "measured_at": "2026-12-22T00:43:19Z",
    "minimums": {
      "bar": 0.9,
      "flagged_pairs_per_cell": 50,
      "flagged_pairs_per_family": 50,
      "later_half_graduates": 150,
      "model_auc_low": 0.8,
      "model_calibration_error": 0.05,
      "paper_trail_pairs": 50,
      "route_overlap_for_label_frequency": 20,
      "route_positives_for_recall": 20,
      "tape_days": 7.0,
      "training_positives": 100
    },
    "model": {
      "auc": null,
      "calibration_error": null,
      "export": null,
      "hash": null,
      "name": null,
      "passed": false,
      "reasons": null
    },
    "notes": [
      "the tape covers 0.0 days of graduates; the suite needs at least 7",
      "0 graduates in the later half; the suite needs at least 150",
      "0 paper-trail pairs among the later half's traders; the suite needs at least 50"
    ],
    "passed": [],
    "reasons": [
      "the tape covers 0.0 days of graduates; the suite needs at least 7",
      "0 graduates in the later half; the suite needs at least 150",
      "0 paper-trail pairs among the later half's traders; the suite needs at least 50"
    ],
    "split": null,
    "state": "not_enough",
    "suite": "validation/1",
    "to": null,
    "trigger": "owner",
    "two_families": {
      "flagged": null,
      "labelled_precision": null
    }
  },
  "words": {
    "headline": "Wallet Forensics reads every graduate's first minutes of trading and asks which wallets are joined by a paper trail and which only move together.",
    "notes": [
      "Moving together is coordination, not ownership: wallets that act at the same moments may be run by different people using the same tools or reacting to the same signal. One owner is said only when a paper trail (funding, transfers, transactions signed together, a lookup table one controls) backs it.",
      "Facts from Solana only: no identities, no judgement of why anyone traded, no rankings of wallets, no alerts that follow a wallet."
    ]
  }
}
