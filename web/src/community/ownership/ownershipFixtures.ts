// The ownership map's fixtures, the brain's own answers from its tests
// (crates/service/tests/community_ownership.rs with OWNERSHIP_DUMP set):
// - `synthetic`: GET /api/v1/ownership/<mint> for the synthetic coin whose
//   holders show every link type (A–H, its creator not recorded here);
// - `usqr`: the USQR split case (19 Dec 2026's 15-minute holders: 19
//   copies of one balance), with the route's `stored` and `check` added;
// - `askChart`: Ask's checked bubble-map chart for the synthetic coin.
// Shared by ownership.test.ts and the Playwright specs.

export const SYNTH_MINT = "75hbt6uvDqjPZ9WgFtMhBnTeyHw7cinoHiz4FD2vEz2d"
export const USQR_MINT = "31Y7i844YXjtiSkMz74NubPHTcfVVFLXSCStbhvvpump"

export const synthetic: Record<string, unknown> = {
  "at": "2026-12-20T12:00:00Z",
  "check": {
    "label": "No entity holds 30% or more",
    "read": "the largest entity (3 linked wallets) holds 27%",
    "rule": "entity_concentration",
    "source": "the ownership map",
    "status": "pass",
    "why": null
  },
  "creator": null,
  "decimals": 6,
  "depth": 20,
  "entities": {
    "likely": [
      {
        "amount": "270000000000000",
        "creator": false,
        "id": "E1",
        "links": [
          "common_funder",
          "token_transfer",
          "fee_payer"
        ],
        "pct": 27.0,
        "rank": 1,
        "size": 3,
        "wallets": [
          "8ESb6S2iPPgUes97tCQJPn7PTNbkWtfQLGqKgFXyvwrr",
          "Gymcte79ALGtFrWybRxqb7M7uRjnbjgaHjGgQf1v4qB8",
          "7LyztUYYUCeNUpKNJScdMoSWiU3DX8qWhUtBM7q8ytux"
        ],
        "words": "3 linked wallets (the same funder, transfers of the coin and the same fee payer)"
      },
      {
        "amount": "140000000000000",
        "creator": false,
        "id": "E2",
        "links": [
          "common_funder",
          "fee_payer",
          "bundle"
        ],
        "pct": 14.0,
        "rank": 2,
        "size": 3,
        "wallets": [
          "9hdr8SYDibjubvqvXXymL53a78EFCvq9utaEuEvp2Qsw",
          "H7jUS1GBHJnrAEm1thGbUBHcRdQWi8Qjqgvre1wLGqqs",
          "46Kq4hASUdvUbwR7s7Pie3x8f4HRB3NLay7Z9jh9eZsB"
        ],
        "words": "3 linked wallets (the same funder, the same fee payer and buys together)"
      },
      {
        "amount": "90000000000000",
        "creator": false,
        "id": "E3",
        "links": [
          "fee_payer",
          "bundle"
        ],
        "pct": 9.0,
        "rank": 3,
        "size": 2,
        "wallets": [
          "61cnDLpUEjgiWXFHvBoSuLDuXp7DJ4gkwdJgnEsKfP1w",
          "CnEDk9HrMnmiHXEV1WFgbVCRteYnPqsJwrTdcZaNhFVW"
        ],
        "words": "2 linked wallets (the same fee payer and buys together)"
      }
    ],
    "strict": [
      {
        "amount": "180000000000000",
        "creator": false,
        "id": "E1",
        "links": [
          "token_transfer",
          "fee_payer"
        ],
        "pct": 18.0,
        "rank": 1,
        "size": 2,
        "wallets": [
          "8ESb6S2iPPgUes97tCQJPn7PTNbkWtfQLGqKgFXyvwrr",
          "7LyztUYYUCeNUpKNJScdMoSWiU3DX8qWhUtBM7q8ytux"
        ],
        "words": "2 linked wallets (transfers of the coin and the same fee payer)"
      },
      {
        "amount": "90000000000000",
        "creator": false,
        "id": "E2",
        "links": [
          "fee_payer",
          "bundle"
        ],
        "pct": 9.0,
        "rank": 2,
        "size": 2,
        "wallets": [
          "61cnDLpUEjgiWXFHvBoSuLDuXp7DJ4gkwdJgnEsKfP1w",
          "CnEDk9HrMnmiHXEV1WFgbVCRteYnPqsJwrTdcZaNhFVW"
        ],
        "words": "2 linked wallets (the same fee payer and buys together)"
      },
      {
        "amount": "90000000000000",
        "creator": false,
        "id": "E3",
        "links": [],
        "pct": 9.0,
        "rank": 3,
        "size": 1,
        "wallets": [
          "Gymcte79ALGtFrWybRxqb7M7uRjnbjgaHjGgQf1v4qB8"
        ],
        "words": "one wallet (Gymc\u20264qB8)"
      },
      {
        "amount": "80000000000000",
        "creator": false,
        "id": "E4",
        "links": [
          "common_funder"
        ],
        "pct": 8.0,
        "rank": 4,
        "size": 2,
        "wallets": [
          "9hdr8SYDibjubvqvXXymL53a78EFCvq9utaEuEvp2Qsw",
          "46Kq4hASUdvUbwR7s7Pie3x8f4HRB3NLay7Z9jh9eZsB"
        ],
        "words": "2 linked wallets (the same funder)"
      },
      {
        "amount": "60000000000000",
        "creator": false,
        "id": "E5",
        "links": [],
        "pct": 6.0,
        "rank": 5,
        "size": 1,
        "wallets": [
          "H7jUS1GBHJnrAEm1thGbUBHcRdQWi8Qjqgvre1wLGqqs"
        ],
        "words": "one wallet (H7jU\u2026Gqqs)"
      }
    ]
  },
  "format": "ownership/1",
  "holders": {
    "accounts": 9,
    "classified": 9,
    "complete": true,
    "list": [
      {
        "accounts": [
          "5f7B1EoYj7WeW9dgHeGXgUHMtiwi7TndNYCN6xkMMt1v"
        ],
        "amount": "500000000000000",
        "kind": "pool",
        "label": {
          "name": "PumpSwap pool",
          "source": "the coin's canonical PumpSwap pool (the address PumpSwap derives for pump.fun's graduates)"
        },
        "pct": 50.0,
        "rank": 1,
        "traced": false,
        "wallet": "HKqo89QYa8GdoQCurR151Ce2sjhwZ1UeA9TCravpztGb"
      },
      {
        "accounts": [
          "3FNdfaVvBWovwuWPug4w5FXfT5dXTYc7td41x7FgqVzo"
        ],
        "acquired": {
          "at": 1797764400,
          "from": null,
          "how": "buy",
          "payer": "8ESb6S2iPPgUes97tCQJPn7PTNbkWtfQLGqKgFXyvwrr",
          "slot": 100,
          "state": "known",
          "tx": "acqA"
        },
        "amount": "100000000000000",
        "funding": {
          "at": 1797757200,
          "from": "CJfRUQxyonG6B5mnztsNUqxknbFT89DJdrdrzV9F96mU",
          "slot": 50,
          "state": "known",
          "tx": "fundA"
        },
        "kind": "person",
        "pct": 10.0,
        "rank": 2,
        "traced": true,
        "wallet": "8ESb6S2iPPgUes97tCQJPn7PTNbkWtfQLGqKgFXyvwrr"
      },
      {
        "accounts": [
          "12K7Lh2D7vmyBstvmLBTBYFxj8cCfw91od53Dm1Cwbd2"
        ],
        "acquired": {
          "at": 1797764401,
          "from": null,
          "how": "buy",
          "payer": "Gymcte79ALGtFrWybRxqb7M7uRjnbjgaHjGgQf1v4qB8",
          "slot": 101,
          "state": "known",
          "tx": "acqB"
        },
        "amount": "90000000000000",
        "funding": {
          "at": 1797759000,
          "from": "CJfRUQxyonG6B5mnztsNUqxknbFT89DJdrdrzV9F96mU",
          "slot": 50,
          "state": "known",
          "tx": "fundB"
        },
        "kind": "person",
        "pct": 9.0,
        "rank": 3,
        "traced": true,
        "wallet": "Gymcte79ALGtFrWybRxqb7M7uRjnbjgaHjGgQf1v4qB8"
      },
      {
        "accounts": [
          "C7ppCo3oiPSZKJ8LCcFustzJnUkAgboAYqn91jPbBMx8"
        ],
        "acquired": {
          "at": 1797764402,
          "from": "8ESb6S2iPPgUes97tCQJPn7PTNbkWtfQLGqKgFXyvwrr",
          "how": "transfer",
          "payer": "8ESb6S2iPPgUes97tCQJPn7PTNbkWtfQLGqKgFXyvwrr",
          "slot": 102,
          "state": "known",
          "tx": "acqC"
        },
        "amount": "80000000000000",
        "funding": {
          "state": "none"
        },
        "kind": "person",
        "pct": 8.0,
        "rank": 4,
        "traced": true,
        "wallet": "7LyztUYYUCeNUpKNJScdMoSWiU3DX8qWhUtBM7q8ytux"
      },
      {
        "accounts": [
          "8d5bxeDiDkUuA69nBBQRdwPLrzTWae12525gHjju7k8z"
        ],
        "acquired": {
          "at": 1797764403,
          "from": null,
          "how": "buy",
          "payer": "3wpYnGqceZ8DzN3guiTd9rrYkWTwTHCChBSuo6cvkXTG",
          "slot": 103,
          "state": "known",
          "tx": "acqD"
        },
        "amount": "70000000000000",
        "funding": {
          "at": 1797763800,
          "from": "46Kq4hASUdvUbwR7s7Pie3x8f4HRB3NLay7Z9jh9eZsB",
          "slot": 50,
          "state": "known",
          "tx": "fundD"
        },
        "kind": "person",
        "pct": 7.0,
        "rank": 5,
        "traced": true,
        "wallet": "9hdr8SYDibjubvqvXXymL53a78EFCvq9utaEuEvp2Qsw"
      },
      {
        "accounts": [
          "EqU5jyT7RC5bx4H5r36Gs1hN1GNnR43HwFSpx4P4UY2J"
        ],
        "acquired": {
          "at": 1797764403,
          "from": null,
          "how": "buy",
          "payer": "3wpYnGqceZ8DzN3guiTd9rrYkWTwTHCChBSuo6cvkXTG",
          "slot": 103,
          "state": "known",
          "tx": "acqE"
        },
        "amount": "60000000000000",
        "funding": {
          "state": "none"
        },
        "kind": "person",
        "pct": 6.0,
        "rank": 6,
        "traced": true,
        "wallet": "H7jUS1GBHJnrAEm1thGbUBHcRdQWi8Qjqgvre1wLGqqs"
      },
      {
        "accounts": [
          "DXN3f65hjw1WGertiRkN79Lj2AqmJmApkp6eCrrxB4Lj"
        ],
        "acquired": {
          "at": 1797764404,
          "from": null,
          "how": "buy",
          "payer": "61cnDLpUEjgiWXFHvBoSuLDuXp7DJ4gkwdJgnEsKfP1w",
          "slot": 104,
          "state": "known",
          "tx": "acqGH"
        },
        "amount": "50000000000000",
        "funding": {
          "state": "none"
        },
        "kind": "person",
        "pct": 5.0,
        "rank": 7,
        "traced": true,
        "wallet": "61cnDLpUEjgiWXFHvBoSuLDuXp7DJ4gkwdJgnEsKfP1w"
      },
      {
        "accounts": [
          "7fh6hopLZZn5EacSzDbnJPRRcvJhof3Tiz7XQuf3dRjZ"
        ],
        "acquired": {
          "at": 1797764404,
          "from": null,
          "how": "buy",
          "payer": "61cnDLpUEjgiWXFHvBoSuLDuXp7DJ4gkwdJgnEsKfP1w",
          "slot": 104,
          "state": "known",
          "tx": "acqGH"
        },
        "amount": "40000000000000",
        "funding": {
          "state": "none"
        },
        "kind": "person",
        "pct": 4.0,
        "rank": 8,
        "traced": true,
        "wallet": "CnEDk9HrMnmiHXEV1WFgbVCRteYnPqsJwrTdcZaNhFVW"
      },
      {
        "accounts": [
          "G4AuyQnVbM2PE2cB3vw7ghgV4mnZZBWwufhZxKoLxMCJ"
        ],
        "acquired": {
          "at": 1797764399,
          "from": null,
          "how": "buy",
          "payer": "46Kq4hASUdvUbwR7s7Pie3x8f4HRB3NLay7Z9jh9eZsB",
          "slot": 99,
          "state": "known",
          "tx": "acqCR"
        },
        "amount": "10000000000000",
        "funding": {
          "state": "none"
        },
        "kind": "person",
        "pct": 1.0,
        "rank": 9,
        "traced": true,
        "wallet": "46Kq4hASUdvUbwR7s7Pie3x8f4HRB3NLay7Z9jh9eZsB"
      }
    ],
    "persons": 8,
    "rest": {
      "amount": "0",
      "pct": 0.0,
      "wallets": 0
    },
    "source": "getProgramAccountsV2",
    "unlisted": {
      "amount": "0",
      "pct": 0.0
    },
    "wallets": 9
  },
  "links": [
    {
      "a": "46Kq4hASUdvUbwR7s7Pie3x8f4HRB3NLay7Z9jh9eZsB",
      "b": "9hdr8SYDibjubvqvXXymL53a78EFCvq9utaEuEvp2Qsw",
      "strength": "certain",
      "txs": [
        "fundD"
      ],
      "type": "common_funder",
      "words": "9hdr\u20262Qsw's first SOL came from 46Kq\u2026eZsB"
    },
    {
      "a": "8ESb6S2iPPgUes97tCQJPn7PTNbkWtfQLGqKgFXyvwrr",
      "b": "Gymcte79ALGtFrWybRxqb7M7uRjnbjgaHjGgQf1v4qB8",
      "strength": "likely",
      "txs": [
        "fundA",
        "fundB"
      ],
      "type": "common_funder",
      "via": "CJfRUQxyonG6B5mnztsNUqxknbFT89DJdrdrzV9F96mU",
      "words": "8ESb\u2026vwrr and Gymc\u20264qB8 got their first SOL from the same wallet (CJfR\u202696mU)"
    },
    {
      "a": "8ESb6S2iPPgUes97tCQJPn7PTNbkWtfQLGqKgFXyvwrr",
      "b": "7LyztUYYUCeNUpKNJScdMoSWiU3DX8qWhUtBM7q8ytux",
      "strength": "certain",
      "txs": [
        "acqC"
      ],
      "type": "token_transfer",
      "words": "8ESb\u2026vwrr sent the coin to 7Lyz\u2026ytux"
    },
    {
      "a": "61cnDLpUEjgiWXFHvBoSuLDuXp7DJ4gkwdJgnEsKfP1w",
      "b": "CnEDk9HrMnmiHXEV1WFgbVCRteYnPqsJwrTdcZaNhFVW",
      "strength": "certain",
      "txs": [
        "acqGH"
      ],
      "type": "fee_payer",
      "words": "61cn\u2026fP1w paid for CnED\u2026hFVW's transaction with the coin"
    },
    {
      "a": "8ESb6S2iPPgUes97tCQJPn7PTNbkWtfQLGqKgFXyvwrr",
      "b": "7LyztUYYUCeNUpKNJScdMoSWiU3DX8qWhUtBM7q8ytux",
      "strength": "certain",
      "txs": [
        "acqC"
      ],
      "type": "fee_payer",
      "words": "8ESb\u2026vwrr paid for 7Lyz\u2026ytux's transaction with the coin"
    },
    {
      "a": "9hdr8SYDibjubvqvXXymL53a78EFCvq9utaEuEvp2Qsw",
      "b": "H7jUS1GBHJnrAEm1thGbUBHcRdQWi8Qjqgvre1wLGqqs",
      "strength": "likely",
      "txs": [
        "acqD",
        "acqE"
      ],
      "type": "fee_payer",
      "via": "3wpYnGqceZ8DzN3guiTd9rrYkWTwTHCChBSuo6cvkXTG",
      "words": "3wpY\u2026kXTG paid for both 9hdr\u20262Qsw's and H7jU\u2026Gqqs's transactions with the coin"
    },
    {
      "a": "61cnDLpUEjgiWXFHvBoSuLDuXp7DJ4gkwdJgnEsKfP1w",
      "b": "CnEDk9HrMnmiHXEV1WFgbVCRteYnPqsJwrTdcZaNhFVW",
      "strength": "certain",
      "txs": [
        "acqGH"
      ],
      "type": "bundle",
      "words": "61cn\u2026fP1w and CnED\u2026hFVW got the coin in one transaction"
    },
    {
      "a": "9hdr8SYDibjubvqvXXymL53a78EFCvq9utaEuEvp2Qsw",
      "b": "H7jUS1GBHJnrAEm1thGbUBHcRdQWi8Qjqgvre1wLGqqs",
      "strength": "likely",
      "txs": [
        "acqD",
        "acqE"
      ],
      "type": "bundle",
      "words": "9hdr\u20262Qsw and H7jU\u2026Gqqs bought in the same slot"
    }
  ],
  "measures": {
    "coverage": {
      "held_pct": 50.0,
      "listed_pct": 100.0,
      "set_aside_pct": 50.0,
      "traced_pct": 100.0
    },
    "gap": {
      "largest_entity_pct": 27.0,
      "largest_wallet_pct": 10.0,
      "points": 17.0
    },
    "likely": {
      "counted": 3,
      "effective_holders": 2.49,
      "gini": 0.24,
      "nakamoto": 1,
      "nakamoto_at_least": null,
      "top10_pct": 50.0,
      "top1_pct": 27.0,
      "top5_pct": 50.0
    },
    "strict": {
      "counted": 5,
      "effective_holders": 4.27,
      "gini": 0.2,
      "nakamoto": 2,
      "nakamoto_at_least": null,
      "top10_pct": 50.0,
      "top1_pct": 18.0,
      "top5_pct": 50.0
    },
    "wallets": {
      "counted": 8,
      "effective_holders": 6.72,
      "gini": 0.245,
      "nakamoto": 3,
      "nakamoto_at_least": null,
      "top10_pct": 50.0,
      "top1_pct": 10.0,
      "top5_pct": 40.0
    }
  },
  "mint": "75hbt6uvDqjPZ9WgFtMhBnTeyHw7cinoHiz4FD2vEz2d",
  "params": {
    "funder_window_h": 72,
    "listed": 100,
    "service_span_s": 3600,
    "service_txs": 1000,
    "slot_crowd": 10,
    "split_min": 10,
    "split_min_pct": 1.0,
    "split_tolerance": 0.001,
    "split_traced": 3
  },
  "pool": "HKqo89QYa8GdoQCurR151Ce2sjhwZ1UeA9TCravpztGb",
  "reads": {
    "budget": 102,
    "by_method": {
      "getMultipleAccounts": 2,
      "getProgramAccountsV2": 1,
      "getSignaturesForAddress": 18,
      "getTransaction": 11
    },
    "calls": 32,
    "credits": 32,
    "evidence": [
      {
        "hash": "4426c8b90bd03c5473349ad442ca025885382b3a0e316c8e96c938d2724f6c90",
        "what": "the mint, its bonding curve and its pool"
      },
      {
        "hash": "4d466930a7c9c5354d96044b13b04ef02608e4627cf34e6d165ebe6457394eea",
        "what": "every holder account of the coin"
      },
      {
        "hash": "18cef0df066986c83fc2f4a6b338516e6eab29c591c49e9cc57c2f3cf9c53c0a",
        "what": "the largest holders' own accounts (for labels)"
      },
      {
        "hash": "20073d02238fcc780addc534bf6588a0df37016514751b36472fc85a54ce1779",
        "what": "a holder's first transaction with the coin"
      },
      {
        "hash": "8ae031f674e86768c6107c5304149fb3ac8ebc96a4eb6f40241b99f79c05e188",
        "what": "a holder's first transaction with the coin"
      },
      {
        "hash": "fc8a84ac94d4219d3ea1e18573c766821dd4f230364e3bfff6c118bd40f63be3",
        "what": "a holder's first transaction with the coin"
      },
      {
        "hash": "8f4571953f63824ed048f105d79a4906458ffc18d49aaadc3ccde0f060c5bcd8",
        "what": "a holder's first transaction with the coin"
      },
      {
        "hash": "70eef52aeaf1d5fda0796b856f76b0b74eac25ae41f0f749922a7e052cfd8b77",
        "what": "a holder's first transaction with the coin"
      },
      {
        "hash": "7871b76ffd87c966c8fa8e69e918f7bbb2e6f10943ae1ff66dd49db6e416d875",
        "what": "a holder's first transaction with the coin"
      },
      {
        "hash": "7871b76ffd87c966c8fa8e69e918f7bbb2e6f10943ae1ff66dd49db6e416d875",
        "what": "a holder's first transaction with the coin"
      },
      {
        "hash": "4f3311a7979c8bcd36cbd8fbab565170463de8dc719cf85bf4a04f5973d79368",
        "what": "a holder's first transaction with the coin"
      },
      {
        "hash": "216fd0ca5ce9d124aa6855730feb991e89f3339aeac4a2f6a9a3dd76376b3b6a",
        "what": "a holder's first funding"
      },
      {
        "hash": "2ccbaa1b1b9b0db0d2d9ff133adf81604f4bb57ec6a687bb8a24dd52471cbc94",
        "what": "a holder's first funding"
      },
      {
        "hash": "ef01e2441c89225f2fc59b044e623b67b85400a02fea7e17faebc188fe11ecf2",
        "what": "a holder's first funding"
      }
    ]
  },
  "services": [],
  "set_aside": {
    "amount": "500000000000000",
    "by_kind": {
      "pool": 50.0
    },
    "pct": 50.0
  },
  "slot": 501,
  "source": "Solana, read by the brain (holder accounts, their owners' accounts and transactions); docs/ownership-1.md says how to recompute it.",
  "sources": [
    "solana"
  ],
  "stage": "demand",
  "stored": {
    "band": 0,
    "built_at": "2026-12-20T12:00:00Z",
    "credits": 32,
    "id": 1,
    "reads": 32,
    "slot": 501,
    "stage": "demand"
  },
  "supply": "1000000000000000",
  "token_program": "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb",
  "trace": {
    "acquisitions_known": 8,
    "budget_stopped": false,
    "depth": 20,
    "funders_known": 3,
    "shared": [],
    "shared_read": 0,
    "traced": 8
  },
  "words": {
    "headline": "The largest entity, 3 linked wallets (the same funder, transfers of the coin and the same fee payer), holds 27% of the supply; the largest single wallet holds 10%.",
    "notes": [
      "Links are facts about transactions, never about who anyone is."
    ]
  }
}

export const usqr: Record<string, unknown> = {
  "at": "2026-12-20T12:00:00Z",
  "creator": null,
  "decimals": 6,
  "depth": 20,
  "entities": {
    "likely": [
      {
        "amount": "9466961600904",
        "creator": false,
        "estimated_pct": 99.7,
        "id": "E1",
        "links": [
          "split"
        ],
        "pct": 0.95,
        "rank": 1,
        "size": 19,
        "wallets": [
          "FR5pWwinRBn35GNhg7bsvw8Q13kRept2pm561DwZCQzT",
          "2FmTRNa4NTmmswmafCReLTHRTEMVEMUmzgRdBLrDRk57",
          "2h5kxRtRLaQ99vMgcTmyZ914bUYBjB5fWifi95mi9v4Y",
          "418ZA3qscM1DRqd8R8Gbgpyucu48Mbbt9krZaTWBCMh2",
          "4Yk9HoDSfJv9QcmJbLcXdWVgS7nfvdUqiVcvbSu8VBru",
          "66fEp6X3QADW85WJ5CLDFzJvMrC44xUjPdanizFxJSC",
          "6hbecbh36EMK6yAi5NZ9bLZEuRsWFt6qLa2SyMQGXs7H",
          "6kFvAsbgjbNbGe4aWz8VT2qHP8EMpNcSw1dkDCynXY7J",
          "79m1zG2f1KEbVLtZNG6B4wtmoMsNDp7dNMmi229i1r69",
          "8MYSVqERgeRW4vyRHsvprTQXXhuabD5RBcB8885EcCzo",
          "8squmWTMsHkFf5FSSAx9U5afqdCwqdLgmqKygTBf3T6U",
          "9psHE3W85Rix7tHc9Q97UCAHG212HADqBryFhPgCjUgh",
          "AN94LscMkJKdyDJi7kwjeE6NNz6guR56zDnsPmx25pe5",
          "DFM1hwbXcgK4GBdvH3EvhVRW1XJVN4jvqzSqW7D5qodQ",
          "EUzYVniKtgNNgFweMtRA9vciTWtE8MDTRfh6ai6VvXoU",
          "EVNwqfgkUnJoMqBqiHgDfa3TLZPQocX1hpcbAXbpcSLv",
          "GH5vcstyxna4n8v4cVXRqBcaJx1vQC9YJiV7hR6aPZ3x",
          "GJHr8Ed7QYcqMtMahHHoEzBki9YaBK3PLjwcwkhfjvWT",
          "J9TUZh2TThczjmGCjkNFha5cmNRJzceNGqvWxmoobyZG"
        ],
        "words": "19 linked wallets (identical balances)"
      }
    ],
    "strict": [
      {
        "amount": "498261137892",
        "creator": false,
        "id": "E1",
        "links": [],
        "pct": 0.05,
        "rank": 1,
        "size": 1,
        "wallets": [
          "FR5pWwinRBn35GNhg7bsvw8Q13kRept2pm561DwZCQzT"
        ],
        "words": "one wallet (FR5p\u2026CQzT)"
      },
      {
        "amount": "498261136834",
        "creator": false,
        "id": "E2",
        "links": [],
        "pct": 0.05,
        "rank": 2,
        "size": 1,
        "wallets": [
          "2FmTRNa4NTmmswmafCReLTHRTEMVEMUmzgRdBLrDRk57"
        ],
        "words": "one wallet (2FmT\u2026Rk57)"
      },
      {
        "amount": "498261136834",
        "creator": false,
        "id": "E3",
        "links": [],
        "pct": 0.05,
        "rank": 3,
        "size": 1,
        "wallets": [
          "2h5kxRtRLaQ99vMgcTmyZ914bUYBjB5fWifi95mi9v4Y"
        ],
        "words": "one wallet (2h5k\u20269v4Y)"
      },
      {
        "amount": "498261136834",
        "creator": false,
        "id": "E4",
        "links": [],
        "pct": 0.05,
        "rank": 4,
        "size": 1,
        "wallets": [
          "418ZA3qscM1DRqd8R8Gbgpyucu48Mbbt9krZaTWBCMh2"
        ],
        "words": "one wallet (418Z\u2026CMh2)"
      },
      {
        "amount": "498261136834",
        "creator": false,
        "id": "E5",
        "links": [],
        "pct": 0.05,
        "rank": 5,
        "size": 1,
        "wallets": [
          "4Yk9HoDSfJv9QcmJbLcXdWVgS7nfvdUqiVcvbSu8VBru"
        ],
        "words": "one wallet (4Yk9\u2026VBru)"
      },
      {
        "amount": "498261136834",
        "creator": false,
        "id": "E6",
        "links": [],
        "pct": 0.05,
        "rank": 6,
        "size": 1,
        "wallets": [
          "66fEp6X3QADW85WJ5CLDFzJvMrC44xUjPdanizFxJSC"
        ],
        "words": "one wallet (66fE\u2026xJSC)"
      },
      {
        "amount": "498261136834",
        "creator": false,
        "id": "E7",
        "links": [],
        "pct": 0.05,
        "rank": 7,
        "size": 1,
        "wallets": [
          "6hbecbh36EMK6yAi5NZ9bLZEuRsWFt6qLa2SyMQGXs7H"
        ],
        "words": "one wallet (6hbe\u2026Xs7H)"
      },
      {
        "amount": "498261136834",
        "creator": false,
        "id": "E8",
        "links": [],
        "pct": 0.05,
        "rank": 8,
        "size": 1,
        "wallets": [
          "6kFvAsbgjbNbGe4aWz8VT2qHP8EMpNcSw1dkDCynXY7J"
        ],
        "words": "one wallet (6kFv\u2026XY7J)"
      },
      {
        "amount": "498261136834",
        "creator": false,
        "id": "E9",
        "links": [],
        "pct": 0.05,
        "rank": 9,
        "size": 1,
        "wallets": [
          "79m1zG2f1KEbVLtZNG6B4wtmoMsNDp7dNMmi229i1r69"
        ],
        "words": "one wallet (79m1\u20261r69)"
      },
      {
        "amount": "498261136834",
        "creator": false,
        "id": "E10",
        "links": [],
        "pct": 0.05,
        "rank": 10,
        "size": 1,
        "wallets": [
          "8MYSVqERgeRW4vyRHsvprTQXXhuabD5RBcB8885EcCzo"
        ],
        "words": "one wallet (8MYS\u2026cCzo)"
      },
      {
        "amount": "498261136834",
        "creator": false,
        "id": "E11",
        "links": [],
        "pct": 0.05,
        "rank": 11,
        "size": 1,
        "wallets": [
          "8squmWTMsHkFf5FSSAx9U5afqdCwqdLgmqKygTBf3T6U"
        ],
        "words": "one wallet (8squ\u20263T6U)"
      },
      {
        "amount": "498261136834",
        "creator": false,
        "id": "E12",
        "links": [],
        "pct": 0.05,
        "rank": 12,
        "size": 1,
        "wallets": [
          "9psHE3W85Rix7tHc9Q97UCAHG212HADqBryFhPgCjUgh"
        ],
        "words": "one wallet (9psH\u2026jUgh)"
      },
      {
        "amount": "498261136834",
        "creator": false,
        "id": "E13",
        "links": [],
        "pct": 0.05,
        "rank": 13,
        "size": 1,
        "wallets": [
          "AN94LscMkJKdyDJi7kwjeE6NNz6guR56zDnsPmx25pe5"
        ],
        "words": "one wallet (AN94\u20265pe5)"
      },
      {
        "amount": "498261136834",
        "creator": false,
        "id": "E14",
        "links": [],
        "pct": 0.05,
        "rank": 14,
        "size": 1,
        "wallets": [
          "DFM1hwbXcgK4GBdvH3EvhVRW1XJVN4jvqzSqW7D5qodQ"
        ],
        "words": "one wallet (DFM1\u2026qodQ)"
      },
      {
        "amount": "498261136834",
        "creator": false,
        "id": "E15",
        "links": [],
        "pct": 0.05,
        "rank": 15,
        "size": 1,
        "wallets": [
          "EUzYVniKtgNNgFweMtRA9vciTWtE8MDTRfh6ai6VvXoU"
        ],
        "words": "one wallet (EUzY\u2026vXoU)"
      },
      {
        "amount": "498261136834",
        "creator": false,
        "id": "E16",
        "links": [],
        "pct": 0.05,
        "rank": 16,
        "size": 1,
        "wallets": [
          "EVNwqfgkUnJoMqBqiHgDfa3TLZPQocX1hpcbAXbpcSLv"
        ],
        "words": "one wallet (EVNw\u2026cSLv)"
      },
      {
        "amount": "498261136834",
        "creator": false,
        "id": "E17",
        "links": [],
        "pct": 0.05,
        "rank": 17,
        "size": 1,
        "wallets": [
          "GH5vcstyxna4n8v4cVXRqBcaJx1vQC9YJiV7hR6aPZ3x"
        ],
        "words": "one wallet (GH5v\u2026PZ3x)"
      },
      {
        "amount": "498261136834",
        "creator": false,
        "id": "E18",
        "links": [],
        "pct": 0.05,
        "rank": 18,
        "size": 1,
        "wallets": [
          "GJHr8Ed7QYcqMtMahHHoEzBki9YaBK3PLjwcwkhfjvWT"
        ],
        "words": "one wallet (GJHr\u2026jvWT)"
      },
      {
        "amount": "498261136834",
        "creator": false,
        "id": "E19",
        "links": [],
        "pct": 0.05,
        "rank": 19,
        "size": 1,
        "wallets": [
          "J9TUZh2TThczjmGCjkNFha5cmNRJzceNGqvWxmoobyZG"
        ],
        "words": "one wallet (J9TU\u2026byZG)"
      }
    ]
  },
  "format": "ownership/1",
  "holders": {
    "accounts": 20,
    "classified": 20,
    "complete": false,
    "list": [
      {
        "accounts": [
          "VguWa8tojvXF1JaPfKEUzDQ9JEpoxewLW3U5b2waHLo"
        ],
        "amount": "3464502606227",
        "kind": "pool",
        "label": {
          "name": "PumpSwap pool",
          "source": "the coin's canonical PumpSwap pool (the address PumpSwap derives for pump.fun's graduates)"
        },
        "pct": 0.35,
        "rank": 1,
        "traced": false,
        "wallet": "51BDEhaTxfvqtQRyT3cVrJfRyDLZQgNEQqEggD8o4eXp"
      },
      {
        "accounts": [
          "2z2FMHzvhLvHPsQ1abqmD23M6eRvCxh98Mji826tFddU"
        ],
        "acquired": {
          "state": "none"
        },
        "amount": "498261137892",
        "funding": {
          "state": "none"
        },
        "kind": "person",
        "pct": 0.05,
        "rank": 2,
        "traced": true,
        "wallet": "FR5pWwinRBn35GNhg7bsvw8Q13kRept2pm561DwZCQzT"
      },
      {
        "accounts": [
          "JDjdujmjAGVdfxg2Ttad6ChepSRupGiHp4PBEZL2JDMy"
        ],
        "acquired": {
          "state": "none"
        },
        "amount": "498261136834",
        "funding": {
          "state": "none"
        },
        "kind": "person",
        "pct": 0.05,
        "rank": 3,
        "traced": true,
        "wallet": "2FmTRNa4NTmmswmafCReLTHRTEMVEMUmzgRdBLrDRk57"
      },
      {
        "accounts": [
          "J9AHajBFdrsqbTfJiLZrpFAAcdPYi6U4zTRken7hSxap"
        ],
        "acquired": {
          "state": "none"
        },
        "amount": "498261136834",
        "funding": {
          "state": "none"
        },
        "kind": "person",
        "pct": 0.05,
        "rank": 4,
        "traced": true,
        "wallet": "2h5kxRtRLaQ99vMgcTmyZ914bUYBjB5fWifi95mi9v4Y"
      },
      {
        "accounts": [
          "J5E5xnLTCqvbgTy7npNNvnqRC4zDcnmUocMtNatpb6Kz"
        ],
        "amount": "498261136834",
        "kind": "person",
        "pct": 0.05,
        "rank": 5,
        "traced": false,
        "wallet": "418ZA3qscM1DRqd8R8Gbgpyucu48Mbbt9krZaTWBCMh2"
      },
      {
        "accounts": [
          "JEFHUd3vJKJqeo1fyLpvoJAiATYYqCKMgjmu1NnACE5u"
        ],
        "amount": "498261136834",
        "kind": "person",
        "pct": 0.05,
        "rank": 6,
        "traced": false,
        "wallet": "4Yk9HoDSfJv9QcmJbLcXdWVgS7nfvdUqiVcvbSu8VBru"
      },
      {
        "accounts": [
          "JBn34dEdgKUZegowBzJeRhFPiUkJJ1zDL2YpMAcotQu9"
        ],
        "amount": "498261136834",
        "kind": "person",
        "pct": 0.05,
        "rank": 7,
        "traced": false,
        "wallet": "66fEp6X3QADW85WJ5CLDFzJvMrC44xUjPdanizFxJSC"
      },
      {
        "accounts": [
          "JDdCC5nXStnkvRtrGQBRLVr63AYxP74CUWYpsW7t6BDr"
        ],
        "amount": "498261136834",
        "kind": "person",
        "pct": 0.05,
        "rank": 8,
        "traced": false,
        "wallet": "6hbecbh36EMK6yAi5NZ9bLZEuRsWFt6qLa2SyMQGXs7H"
      },
      {
        "accounts": [
          "J7qwQZ8p78XMGERepbkWJsAZRmEGDzkmzNfVh3C4pSNo"
        ],
        "amount": "498261136834",
        "kind": "person",
        "pct": 0.05,
        "rank": 9,
        "traced": false,
        "wallet": "6kFvAsbgjbNbGe4aWz8VT2qHP8EMpNcSw1dkDCynXY7J"
      },
      {
        "accounts": [
          "J8Jt2PW94JNPY4uZ5Mjr2TpXfaYQvwW274ppQoRG1pgd"
        ],
        "amount": "498261136834",
        "kind": "person",
        "pct": 0.05,
        "rank": 10,
        "traced": false,
        "wallet": "79m1zG2f1KEbVLtZNG6B4wtmoMsNDp7dNMmi229i1r69"
      },
      {
        "accounts": [
          "JCMq668vguXKSsGqtZMMwg1zZpUcx68mbrvZj8GL4Zh6"
        ],
        "amount": "498261136834",
        "kind": "person",
        "pct": 0.05,
        "rank": 11,
        "traced": false,
        "wallet": "8MYSVqERgeRW4vyRHsvprTQXXhuabD5RBcB8885EcCzo"
      },
      {
        "accounts": [
          "JCivsKGg8vGbnEfpZDbeBcyiLCwRdrXPqQj2A9ABGWij"
        ],
        "amount": "498261136834",
        "kind": "person",
        "pct": 0.05,
        "rank": 12,
        "traced": false,
        "wallet": "8squmWTMsHkFf5FSSAx9U5afqdCwqdLgmqKygTBf3T6U"
      },
      {
        "accounts": [
          "JChv6XFmaeYKispHF1uQfx8JLbhfqKRAhjFrwvNoWm75"
        ],
        "amount": "498261136834",
        "kind": "person",
        "pct": 0.05,
        "rank": 13,
        "traced": false,
        "wallet": "9psHE3W85Rix7tHc9Q97UCAHG212HADqBryFhPgCjUgh"
      },
      {
        "accounts": [
          "JCGRRp2PMHVgSvafC523vnCfbw58riFbjiREnNTTeBbt"
        ],
        "amount": "498261136834",
        "kind": "person",
        "pct": 0.05,
        "rank": 14,
        "traced": false,
        "wallet": "AN94LscMkJKdyDJi7kwjeE6NNz6guR56zDnsPmx25pe5"
      },
      {
        "accounts": [
          "J55fitqf7WrDCk6Ud1xGzerbFgSYL9EQbJqhW6nVWb5N"
        ],
        "amount": "498261136834",
        "kind": "person",
        "pct": 0.05,
        "rank": 15,
        "traced": false,
        "wallet": "DFM1hwbXcgK4GBdvH3EvhVRW1XJVN4jvqzSqW7D5qodQ"
      },
      {
        "accounts": [
          "J52FE51QgcKm2mpQ9QyyEKKmZq1KJr6FGWjYs48riR5h"
        ],
        "amount": "498261136834",
        "kind": "person",
        "pct": 0.05,
        "rank": 16,
        "traced": false,
        "wallet": "EUzYVniKtgNNgFweMtRA9vciTWtE8MDTRfh6ai6VvXoU"
      },
      {
        "accounts": [
          "JA9dkNSK17Jzpxm2qNzEpEoXQVcrLrcFMS2736fpXaph"
        ],
        "amount": "498261136834",
        "kind": "person",
        "pct": 0.05,
        "rank": 17,
        "traced": false,
        "wallet": "EVNwqfgkUnJoMqBqiHgDfa3TLZPQocX1hpcbAXbpcSLv"
      },
      {
        "accounts": [
          "J8NSsufdzYpidwyh7cUUq8paENPkQDXVg68caUwezKBL"
        ],
        "amount": "498261136834",
        "kind": "person",
        "pct": 0.05,
        "rank": 18,
        "traced": false,
        "wallet": "GH5vcstyxna4n8v4cVXRqBcaJx1vQC9YJiV7hR6aPZ3x"
      },
      {
        "accounts": [
          "JDd1KZvaxNuMCsZkqcFpqVy9dbCEcC1mg2gXWuMz9UAn"
        ],
        "amount": "498261136834",
        "kind": "person",
        "pct": 0.05,
        "rank": 19,
        "traced": false,
        "wallet": "GJHr8Ed7QYcqMtMahHHoEzBki9YaBK3PLjwcwkhfjvWT"
      },
      {
        "accounts": [
          "J84JU3nmb4TLuJ22891k7bi4q8HpokNDYFRbVgAEp8dU"
        ],
        "amount": "498261136834",
        "kind": "person",
        "pct": 0.05,
        "rank": 20,
        "traced": false,
        "wallet": "J9TUZh2TThczjmGCjkNFha5cmNRJzceNGqvWxmoobyZG"
      }
    ],
    "persons": 19,
    "rest": {
      "amount": "0",
      "pct": 0.0,
      "wallets": 0
    },
    "source": "getTokenLargestAccounts",
    "unlisted": {
      "amount": "987056509473558",
      "pct": 98.71
    },
    "wallets": 20
  },
  "links": [
    {
      "a": "FR5pWwinRBn35GNhg7bsvw8Q13kRept2pm561DwZCQzT",
      "b": "2FmTRNa4NTmmswmafCReLTHRTEMVEMUmzgRdBLrDRk57",
      "strength": "likely",
      "txs": [],
      "type": "split",
      "words": "FR5p\u2026CQzT and 2FmT\u2026Rk57 hold the same amount, part of a supply split into copies"
    },
    {
      "a": "FR5pWwinRBn35GNhg7bsvw8Q13kRept2pm561DwZCQzT",
      "b": "2h5kxRtRLaQ99vMgcTmyZ914bUYBjB5fWifi95mi9v4Y",
      "strength": "likely",
      "txs": [],
      "type": "split",
      "words": "FR5p\u2026CQzT and 2h5k\u20269v4Y hold the same amount, part of a supply split into copies"
    },
    {
      "a": "FR5pWwinRBn35GNhg7bsvw8Q13kRept2pm561DwZCQzT",
      "b": "418ZA3qscM1DRqd8R8Gbgpyucu48Mbbt9krZaTWBCMh2",
      "strength": "likely",
      "txs": [],
      "type": "split",
      "words": "FR5p\u2026CQzT and 418Z\u2026CMh2 hold the same amount, part of a supply split into copies"
    },
    {
      "a": "FR5pWwinRBn35GNhg7bsvw8Q13kRept2pm561DwZCQzT",
      "b": "4Yk9HoDSfJv9QcmJbLcXdWVgS7nfvdUqiVcvbSu8VBru",
      "strength": "likely",
      "txs": [],
      "type": "split",
      "words": "FR5p\u2026CQzT and 4Yk9\u2026VBru hold the same amount, part of a supply split into copies"
    },
    {
      "a": "FR5pWwinRBn35GNhg7bsvw8Q13kRept2pm561DwZCQzT",
      "b": "66fEp6X3QADW85WJ5CLDFzJvMrC44xUjPdanizFxJSC",
      "strength": "likely",
      "txs": [],
      "type": "split",
      "words": "FR5p\u2026CQzT and 66fE\u2026xJSC hold the same amount, part of a supply split into copies"
    },
    {
      "a": "FR5pWwinRBn35GNhg7bsvw8Q13kRept2pm561DwZCQzT",
      "b": "6hbecbh36EMK6yAi5NZ9bLZEuRsWFt6qLa2SyMQGXs7H",
      "strength": "likely",
      "txs": [],
      "type": "split",
      "words": "FR5p\u2026CQzT and 6hbe\u2026Xs7H hold the same amount, part of a supply split into copies"
    },
    {
      "a": "FR5pWwinRBn35GNhg7bsvw8Q13kRept2pm561DwZCQzT",
      "b": "6kFvAsbgjbNbGe4aWz8VT2qHP8EMpNcSw1dkDCynXY7J",
      "strength": "likely",
      "txs": [],
      "type": "split",
      "words": "FR5p\u2026CQzT and 6kFv\u2026XY7J hold the same amount, part of a supply split into copies"
    },
    {
      "a": "FR5pWwinRBn35GNhg7bsvw8Q13kRept2pm561DwZCQzT",
      "b": "79m1zG2f1KEbVLtZNG6B4wtmoMsNDp7dNMmi229i1r69",
      "strength": "likely",
      "txs": [],
      "type": "split",
      "words": "FR5p\u2026CQzT and 79m1\u20261r69 hold the same amount, part of a supply split into copies"
    },
    {
      "a": "FR5pWwinRBn35GNhg7bsvw8Q13kRept2pm561DwZCQzT",
      "b": "8MYSVqERgeRW4vyRHsvprTQXXhuabD5RBcB8885EcCzo",
      "strength": "likely",
      "txs": [],
      "type": "split",
      "words": "FR5p\u2026CQzT and 8MYS\u2026cCzo hold the same amount, part of a supply split into copies"
    },
    {
      "a": "FR5pWwinRBn35GNhg7bsvw8Q13kRept2pm561DwZCQzT",
      "b": "8squmWTMsHkFf5FSSAx9U5afqdCwqdLgmqKygTBf3T6U",
      "strength": "likely",
      "txs": [],
      "type": "split",
      "words": "FR5p\u2026CQzT and 8squ\u20263T6U hold the same amount, part of a supply split into copies"
    },
    {
      "a": "FR5pWwinRBn35GNhg7bsvw8Q13kRept2pm561DwZCQzT",
      "b": "9psHE3W85Rix7tHc9Q97UCAHG212HADqBryFhPgCjUgh",
      "strength": "likely",
      "txs": [],
      "type": "split",
      "words": "FR5p\u2026CQzT and 9psH\u2026jUgh hold the same amount, part of a supply split into copies"
    },
    {
      "a": "FR5pWwinRBn35GNhg7bsvw8Q13kRept2pm561DwZCQzT",
      "b": "AN94LscMkJKdyDJi7kwjeE6NNz6guR56zDnsPmx25pe5",
      "strength": "likely",
      "txs": [],
      "type": "split",
      "words": "FR5p\u2026CQzT and AN94\u20265pe5 hold the same amount, part of a supply split into copies"
    },
    {
      "a": "FR5pWwinRBn35GNhg7bsvw8Q13kRept2pm561DwZCQzT",
      "b": "DFM1hwbXcgK4GBdvH3EvhVRW1XJVN4jvqzSqW7D5qodQ",
      "strength": "likely",
      "txs": [],
      "type": "split",
      "words": "FR5p\u2026CQzT and DFM1\u2026qodQ hold the same amount, part of a supply split into copies"
    },
    {
      "a": "FR5pWwinRBn35GNhg7bsvw8Q13kRept2pm561DwZCQzT",
      "b": "EUzYVniKtgNNgFweMtRA9vciTWtE8MDTRfh6ai6VvXoU",
      "strength": "likely",
      "txs": [],
      "type": "split",
      "words": "FR5p\u2026CQzT and EUzY\u2026vXoU hold the same amount, part of a supply split into copies"
    },
    {
      "a": "FR5pWwinRBn35GNhg7bsvw8Q13kRept2pm561DwZCQzT",
      "b": "EVNwqfgkUnJoMqBqiHgDfa3TLZPQocX1hpcbAXbpcSLv",
      "strength": "likely",
      "txs": [],
      "type": "split",
      "words": "FR5p\u2026CQzT and EVNw\u2026cSLv hold the same amount, part of a supply split into copies"
    },
    {
      "a": "FR5pWwinRBn35GNhg7bsvw8Q13kRept2pm561DwZCQzT",
      "b": "GH5vcstyxna4n8v4cVXRqBcaJx1vQC9YJiV7hR6aPZ3x",
      "strength": "likely",
      "txs": [],
      "type": "split",
      "words": "FR5p\u2026CQzT and GH5v\u2026PZ3x hold the same amount, part of a supply split into copies"
    },
    {
      "a": "FR5pWwinRBn35GNhg7bsvw8Q13kRept2pm561DwZCQzT",
      "b": "GJHr8Ed7QYcqMtMahHHoEzBki9YaBK3PLjwcwkhfjvWT",
      "strength": "likely",
      "txs": [],
      "type": "split",
      "words": "FR5p\u2026CQzT and GJHr\u2026jvWT hold the same amount, part of a supply split into copies"
    },
    {
      "a": "FR5pWwinRBn35GNhg7bsvw8Q13kRept2pm561DwZCQzT",
      "b": "J9TUZh2TThczjmGCjkNFha5cmNRJzceNGqvWxmoobyZG",
      "strength": "likely",
      "txs": [],
      "type": "split",
      "words": "FR5p\u2026CQzT and J9TU\u2026byZG hold the same amount, part of a supply split into copies"
    }
  ],
  "measures": {
    "coverage": {
      "held_pct": 99.65,
      "listed_pct": 0.95,
      "set_aside_pct": 0.35,
      "traced_pct": 0.15
    },
    "gap": {
      "largest_entity_pct": 99.7,
      "largest_wallet_pct": 0.05,
      "points": 99.65
    },
    "likely": {
      "counted": 1,
      "effective_holders": 11080.36,
      "gini": 0.0,
      "nakamoto": null,
      "nakamoto_at_least": 2,
      "top10_pct": 0.95,
      "top1_pct": 0.95,
      "top5_pct": 0.95
    },
    "strict": {
      "counted": 19,
      "effective_holders": 210526.82,
      "gini": 0.0,
      "nakamoto": null,
      "nakamoto_at_least": 20,
      "top10_pct": 0.5,
      "top1_pct": 0.05,
      "top5_pct": 0.25
    },
    "wallets": {
      "counted": 19,
      "effective_holders": 210526.82,
      "gini": 0.0,
      "nakamoto": null,
      "nakamoto_at_least": 20,
      "top10_pct": 0.5,
      "top1_pct": 0.05,
      "top5_pct": 0.25
    }
  },
  "mint": "31Y7i844YXjtiSkMz74NubPHTcfVVFLXSCStbhvvpump",
  "params": {
    "funder_window_h": 72,
    "listed": 100,
    "service_span_s": 3600,
    "service_txs": 1000,
    "slot_crowd": 10,
    "split_min": 10,
    "split_min_pct": 1.0,
    "split_tolerance": 0.001,
    "split_traced": 3
  },
  "pool": "51BDEhaTxfvqtQRyT3cVrJfRyDLZQgNEQqEggD8o4eXp",
  "reads": {
    "budget": 102,
    "by_method": {
      "getMultipleAccounts": 3,
      "getProgramAccountsV2": 1,
      "getSignaturesForAddress": 6,
      "getTokenLargestAccounts": 1
    },
    "calls": 11,
    "credits": 11,
    "evidence": [
      {
        "hash": "0ea2997cec2dc4fb37d97a1e706d95c99756f823479297a6c446d603bb9bf55b",
        "what": "the mint, its bonding curve and its pool"
      },
      {
        "hash": "5ac124ce54698ec846e34acd1fcce8c1d3c752ae4dcdd955684f87efa027d1ad",
        "what": "the largest holder accounts"
      },
      {
        "hash": "d8d836f2282d9af5079632f1b6c8b2dbb80eb82345c38ea1555c6bd0eeb6637e",
        "what": "the largest holder accounts' owners"
      },
      {
        "hash": "be782534b191d85c23954d207336dc8308c956406bc79b3c79b19188bf67c730",
        "what": "the largest holders' own accounts (for labels)"
      }
    ]
  },
  "services": [],
  "set_aside": {
    "amount": "3464502606227",
    "by_kind": {
      "pool": 0.35
    },
    "pct": 0.35
  },
  "slot": 483237199,
  "stage": "demand",
  "supply": "999987973680689",
  "token_program": "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb",
  "trace": {
    "acquisitions_known": 0,
    "budget_stopped": false,
    "depth": 20,
    "funders_known": 0,
    "shared": [],
    "shared_read": 0,
    "traced": 3
  },
  "words": {
    "headline": "The largest entity, 19 linked wallets (identical balances), holds about 99.7% of the supply; the largest single wallet holds 0.05%.",
    "notes": [
      "Solana lists only the 20 largest accounts here, so the rest of the holders (98.7% of the supply) aren't in the map.",
      "About 2000 accounts hold the same amount each (99.7% together, estimated from the listed copies).",
      "Links are facts about transactions, never about who anyone is."
    ]
  },
  "stored": {
    "id": 7,
    "stage": "demand",
    "slot": 483237199,
    "band": 644316,
    "built_at": "2026-12-20T12:00:00Z",
    "reads": 11,
    "credits": 11
  },
  "check": {
    "rule": "entity_concentration",
    "label": "No entity holds 30% or more",
    "status": "fail",
    "read": "the largest entity (19 linked wallets) holds about 99.7%",
    "why": "one entity (19 linked wallets) holds about 99.7% of the supply",
    "source": "the ownership map"
  },
  "sources": [
    "solana"
  ]
}

export const askChart: Record<string, unknown> = {
  "at": 1,
  "coverage_pct": 100.0,
  "entities": {
    "likely": [
      {
        "estimated_pct": null,
        "id": "E1",
        "pct": 27.0,
        "size": 3,
        "words": "3 linked wallets (the same funder, transfers of the coin and the same fee payer)"
      },
      {
        "estimated_pct": null,
        "id": "E2",
        "pct": 14.0,
        "size": 3,
        "words": "3 linked wallets with the creator (the same fee payer, buys together and the creator)"
      },
      {
        "estimated_pct": null,
        "id": "E3",
        "pct": 9.0,
        "size": 2,
        "words": "2 linked wallets (the same fee payer and buys together)"
      }
    ],
    "strict": [
      {
        "estimated_pct": null,
        "id": "E1",
        "pct": 18.0,
        "size": 2,
        "words": "2 linked wallets (transfers of the coin and the same fee payer)"
      },
      {
        "estimated_pct": null,
        "id": "E2",
        "pct": 9.0,
        "size": 1,
        "words": "one wallet (5Ci9\u2026g2Pa)"
      },
      {
        "estimated_pct": null,
        "id": "E3",
        "pct": 9.0,
        "size": 2,
        "words": "2 linked wallets (the same fee payer and buys together)"
      },
      {
        "estimated_pct": null,
        "id": "E4",
        "pct": 8.0,
        "size": 2,
        "words": "2 linked wallets with the creator (the creator)"
      },
      {
        "estimated_pct": null,
        "id": "E5",
        "pct": 6.0,
        "size": 1,
        "words": "one wallet (HYxY\u2026VBJf)"
      }
    ]
  },
  "links": [
    {
      "a": "n2",
      "b": "n3",
      "strength": "likely",
      "tx": "fundA",
      "type": "common_funder",
      "words": "FVwv\u2026Ygf1 and 5Ci9\u2026g2Pa got their first SOL from the same wallet (5mce\u2026ywAK)"
    },
    {
      "a": "n2",
      "b": "n4",
      "strength": "certain",
      "tx": "acqC",
      "type": "token_transfer",
      "words": "FVwv\u2026Ygf1 sent the coin to 25dq\u2026nexA"
    },
    {
      "a": "n2",
      "b": "n4",
      "strength": "certain",
      "tx": "acqC",
      "type": "fee_payer",
      "words": "FVwv\u2026Ygf1 paid for 25dq\u2026nexA's transaction with the coin"
    },
    {
      "a": "n5",
      "b": "n6",
      "strength": "likely",
      "tx": "acqD",
      "type": "fee_payer",
      "words": "J1by\u2026XZm5 paid for both 7x1K\u2026S9ib's and HYxY\u2026VBJf's transactions with the coin"
    },
    {
      "a": "n7",
      "b": "n8",
      "strength": "certain",
      "tx": "acqGH",
      "type": "fee_payer",
      "words": "CzxE\u2026mnbd paid for Bqvw\u20261Ji8's transaction with the coin"
    },
    {
      "a": "n5",
      "b": "n6",
      "strength": "likely",
      "tx": "acqD",
      "type": "bundle",
      "words": "7x1K\u2026S9ib and HYxY\u2026VBJf bought in the same slot"
    },
    {
      "a": "n8",
      "b": "n7",
      "strength": "certain",
      "tx": "acqGH",
      "type": "bundle",
      "words": "Bqvw\u20261Ji8 and CzxE\u2026mnbd got the coin in one transaction"
    },
    {
      "a": "n9",
      "b": "n5",
      "strength": "certain",
      "tx": "fundD",
      "type": "creator",
      "words": "the creator J2vj\u2026cdpD sent 7x1K\u2026S9ib its first SOL"
    }
  ],
  "nodes": [
    {
      "creator": false,
      "id": "n1",
      "kind": "pool",
      "label": "C2Lz\u2026RAwU",
      "likely": null,
      "name": "PumpSwap pool",
      "pct": 50.0,
      "strict": null
    },
    {
      "creator": false,
      "id": "n2",
      "kind": "person",
      "label": "FVwv\u2026Ygf1",
      "likely": "E1",
      "name": null,
      "pct": 10.0,
      "strict": "E1"
    },
    {
      "creator": false,
      "id": "n3",
      "kind": "person",
      "label": "5Ci9\u2026g2Pa",
      "likely": "E1",
      "name": null,
      "pct": 9.0,
      "strict": "E2"
    },
    {
      "creator": false,
      "id": "n4",
      "kind": "person",
      "label": "25dq\u2026nexA",
      "likely": "E1",
      "name": null,
      "pct": 8.0,
      "strict": "E1"
    },
    {
      "creator": false,
      "id": "n5",
      "kind": "person",
      "label": "7x1K\u2026S9ib",
      "likely": "E2",
      "name": null,
      "pct": 7.0,
      "strict": "E4"
    },
    {
      "creator": false,
      "id": "n6",
      "kind": "person",
      "label": "HYxY\u2026VBJf",
      "likely": "E2",
      "name": null,
      "pct": 6.0,
      "strict": "E5"
    },
    {
      "creator": false,
      "id": "n7",
      "kind": "person",
      "label": "CzxE\u2026mnbd",
      "likely": "E3",
      "name": null,
      "pct": 5.0,
      "strict": "E3"
    },
    {
      "creator": false,
      "id": "n8",
      "kind": "person",
      "label": "Bqvw\u20261Ji8",
      "likely": "E3",
      "name": null,
      "pct": 4.0,
      "strict": "E3"
    },
    {
      "creator": true,
      "id": "n9",
      "kind": "person",
      "label": "J2vj\u2026cdpD",
      "likely": "E2",
      "name": null,
      "pct": 1.0,
      "strict": "E4"
    }
  ],
  "sources": [
    "solana"
  ],
  "title": "Who owns the coin",
  "type": "bubbles",
  "unit": "pct",
  "view": "likely"
}

/** The answer while a map is being built. */
export const building = { format: 'ownership/1', state: 'building', retry_after: 1, message: 'The brain is reading Solana for this map now; ask again in a few seconds.' }
