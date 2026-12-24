// Wallet Forensics' fixtures: the brain's own answers (`ownership/2`), dumped by
// crates/service/tests/community_forensics.rs (FORENSICS_DUMP=<dir>) from its seeded tape: thirty
// graduates read and one skipped; X and Y entering ten coins together with the same uncommon settings;
// a sniper; A funding B; P paying T1's fee. Regenerate them with the test, never by hand.

/** X's page as a visitor sees it: behaviour being validated, no coordination links. */
export const walletVisitor = {
  "activity": {
    "buys": 10,
    "coins": 10,
    "days": 60,
    "first_at": "2026-12-19T05:01:20Z",
    "last_at": "2026-12-20T08:07:59.600Z",
    "paid_by_others": 0,
    "paid_for_others": 0,
    "recent": [
      {
        "buys": 1,
        "created": false,
        "first_buy_offset_slots": 1199,
        "first_sell_offset_slots": null,
        "graduated_at": "2026-12-20T08:00:00Z",
        "mint": "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "sells": 0,
        "sol_in": 0.1,
        "sol_out": 0.0,
        "symbol": "C27"
      },
      {
        "buys": 1,
        "created": false,
        "first_buy_offset_slots": 1088,
        "first_sell_offset_slots": null,
        "graduated_at": "2026-12-20T05:00:00Z",
        "mint": "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
        "sells": 0,
        "sol_in": 0.1,
        "sol_out": 0.0,
        "symbol": "C24"
      },
      {
        "buys": 1,
        "created": false,
        "first_buy_offset_slots": 977,
        "first_sell_offset_slots": null,
        "graduated_at": "2026-12-20T02:00:00Z",
        "mint": "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
        "sells": 0,
        "sol_in": 0.1,
        "sol_out": 0.0,
        "symbol": "C21"
      },
      {
        "buys": 1,
        "created": false,
        "first_buy_offset_slots": 866,
        "first_sell_offset_slots": null,
        "graduated_at": "2026-12-19T23:00:00Z",
        "mint": "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
        "sells": 0,
        "sol_in": 0.1,
        "sol_out": 0.0,
        "symbol": "C18"
      },
      {
        "buys": 1,
        "created": false,
        "first_buy_offset_slots": 755,
        "first_sell_offset_slots": null,
        "graduated_at": "2026-12-19T20:00:00Z",
        "mint": "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "sells": 0,
        "sol_in": 0.1,
        "sol_out": 0.0,
        "symbol": "C15"
      },
      {
        "buys": 1,
        "created": false,
        "first_buy_offset_slots": 644,
        "first_sell_offset_slots": null,
        "graduated_at": "2026-12-19T17:00:00Z",
        "mint": "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
        "sells": 0,
        "sol_in": 0.1,
        "sol_out": 0.0,
        "symbol": "C12"
      },
      {
        "buys": 1,
        "created": false,
        "first_buy_offset_slots": 533,
        "first_sell_offset_slots": null,
        "graduated_at": "2026-12-19T14:00:00Z",
        "mint": "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
        "sells": 0,
        "sol_in": 0.1,
        "sol_out": 0.0,
        "symbol": "C9"
      },
      {
        "buys": 1,
        "created": false,
        "first_buy_offset_slots": 422,
        "first_sell_offset_slots": null,
        "graduated_at": "2026-12-19T11:00:00Z",
        "mint": "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
        "sells": 0,
        "sol_in": 0.1,
        "sol_out": 0.0,
        "symbol": "C6"
      },
      {
        "buys": 1,
        "created": false,
        "first_buy_offset_slots": 311,
        "first_sell_offset_slots": null,
        "graduated_at": "2026-12-19T08:00:00Z",
        "mint": "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
        "sells": 0,
        "sol_in": 0.1,
        "sol_out": 0.0,
        "symbol": "C3"
      },
      {
        "buys": 1,
        "created": false,
        "first_buy_offset_slots": 200,
        "first_sell_offset_slots": null,
        "graduated_at": "2026-12-19T05:00:00Z",
        "mint": "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5",
        "sells": 0,
        "sol_in": 0.1,
        "sol_out": 0.0,
        "symbol": "C0"
      }
    ],
    "sells": 0,
    "sol_in": 1.0,
    "sol_out": 0.0
  },
  "behaviour": {
    "public": false,
    "shown": false,
    "unvalidated": false,
    "words": "Behavioural findings (wallets moving together) are being validated and aren't shown yet: they appear only once a published validation shows they are right at least 90% of the time with two independent kinds of evidence. Until then this page shows coverage, roles, trading facts and paper-trail links only."
  },
  "coverage": {
    "words": "From graduates' early windows the brain read in the last 60 days (each pool's first minutes and each bonding curve's last minutes); trading outside them isn't seen."
  },
  "format": "ownership/2",
  "groups": [],
  "internal": false,
  "kind": "wallet",
  "links": [],
  "ownership_map": [],
  "role": "holder",
  "role_words": "bought in graduates' first minutes and mostly didn't sell within them",
  "roles": [],
  "run": {
    "built_at": "2026-12-20T12:00:00Z",
    "coins": 30,
    "from": "2026-12-06T12:00:00Z",
    "id": 1,
    "method": "ownership/2.1",
    "to": "2026-12-20T12:00:00Z",
    "wallets": 30
  },
  "short": "7ktZ…iKFh",
  "sources": [
    "solana"
  ],
  "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
  "words": {
    "headline": "7ktZ…iKFh traded 10 graduates in their first minutes (60 days read): 10 buys, 0 sells; bought in graduates' first minutes and mostly didn't sell within them.",
    "notes": [
      "Behavioural findings (wallets moving together) are being validated and aren't shown yet: they appear only once a published validation shows they are right at least 90% of the time with two independent kinds of evidence. Until then this page shows coverage, roles, trading facts and paper-trail links only.",
      "Moving together is coordination, not ownership: wallets that act at the same moments may be run by different people using the same tools or reacting to the same signal. One owner is said only when a paper trail (funding, transfers, transactions signed together, a lookup table one controls) backs it."
    ]
  }
} as const

/** X's page with the owner's token: its coordination links, marked internal. */
export const walletOwner = {
  "activity": {
    "buys": 10,
    "coins": 10,
    "days": 60,
    "first_at": "2026-12-19T05:01:20Z",
    "last_at": "2026-12-20T08:07:59.600Z",
    "paid_by_others": 0,
    "paid_for_others": 0,
    "recent": [
      {
        "buys": 1,
        "created": false,
        "first_buy_offset_slots": 1199,
        "first_sell_offset_slots": null,
        "graduated_at": "2026-12-20T08:00:00Z",
        "mint": "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "sells": 0,
        "sol_in": 0.1,
        "sol_out": 0.0,
        "symbol": "C27"
      },
      {
        "buys": 1,
        "created": false,
        "first_buy_offset_slots": 1088,
        "first_sell_offset_slots": null,
        "graduated_at": "2026-12-20T05:00:00Z",
        "mint": "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
        "sells": 0,
        "sol_in": 0.1,
        "sol_out": 0.0,
        "symbol": "C24"
      },
      {
        "buys": 1,
        "created": false,
        "first_buy_offset_slots": 977,
        "first_sell_offset_slots": null,
        "graduated_at": "2026-12-20T02:00:00Z",
        "mint": "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
        "sells": 0,
        "sol_in": 0.1,
        "sol_out": 0.0,
        "symbol": "C21"
      },
      {
        "buys": 1,
        "created": false,
        "first_buy_offset_slots": 866,
        "first_sell_offset_slots": null,
        "graduated_at": "2026-12-19T23:00:00Z",
        "mint": "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
        "sells": 0,
        "sol_in": 0.1,
        "sol_out": 0.0,
        "symbol": "C18"
      },
      {
        "buys": 1,
        "created": false,
        "first_buy_offset_slots": 755,
        "first_sell_offset_slots": null,
        "graduated_at": "2026-12-19T20:00:00Z",
        "mint": "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "sells": 0,
        "sol_in": 0.1,
        "sol_out": 0.0,
        "symbol": "C15"
      },
      {
        "buys": 1,
        "created": false,
        "first_buy_offset_slots": 644,
        "first_sell_offset_slots": null,
        "graduated_at": "2026-12-19T17:00:00Z",
        "mint": "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
        "sells": 0,
        "sol_in": 0.1,
        "sol_out": 0.0,
        "symbol": "C12"
      },
      {
        "buys": 1,
        "created": false,
        "first_buy_offset_slots": 533,
        "first_sell_offset_slots": null,
        "graduated_at": "2026-12-19T14:00:00Z",
        "mint": "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
        "sells": 0,
        "sol_in": 0.1,
        "sol_out": 0.0,
        "symbol": "C9"
      },
      {
        "buys": 1,
        "created": false,
        "first_buy_offset_slots": 422,
        "first_sell_offset_slots": null,
        "graduated_at": "2026-12-19T11:00:00Z",
        "mint": "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
        "sells": 0,
        "sol_in": 0.1,
        "sol_out": 0.0,
        "symbol": "C6"
      },
      {
        "buys": 1,
        "created": false,
        "first_buy_offset_slots": 311,
        "first_sell_offset_slots": null,
        "graduated_at": "2026-12-19T08:00:00Z",
        "mint": "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
        "sells": 0,
        "sol_in": 0.1,
        "sol_out": 0.0,
        "symbol": "C3"
      },
      {
        "buys": 1,
        "created": false,
        "first_buy_offset_slots": 200,
        "first_sell_offset_slots": null,
        "graduated_at": "2026-12-19T05:00:00Z",
        "mint": "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5",
        "sells": 0,
        "sol_in": 0.1,
        "sol_out": 0.0,
        "symbol": "C0"
      }
    ],
    "sells": 0,
    "sol_in": 1.0,
    "sol_out": 0.0
  },
  "behaviour": {
    "public": false,
    "shown": true,
    "unvalidated": false,
    "words": null
  },
  "coverage": {
    "words": "From graduates' early windows the brain read in the last 60 days (each pool's first minutes and each bonding curve's last minutes); trading outside them isn't seen."
  },
  "format": "ownership/2",
  "groups": [
    {
      "capped": false,
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
        "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
        "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
        "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
        "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_count": 10,
      "core": [
        "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
        "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
      ],
      "error_rate": {
        "co_entry": {
          "strong": {
            "value": null,
            "words": "not yet measured"
          }
        },
        "co_excite": {
          "moderate": {
            "value": null,
            "words": "not yet measured"
          }
        },
        "rare_overlap": {
          "weak": {
            "value": null,
            "words": "not yet measured"
          }
        },
        "same_playbook": {
          "moderate": {
            "value": null,
            "words": "not yet measured"
          }
        },
        "same_settings": {
          "moderate": {
            "value": null,
            "words": "not yet measured"
          }
        }
      },
      "families": [
        "overlap",
        "playbook",
        "settings",
        "timing"
      ],
      "id": "e0bb88848ed34851",
      "internal": true,
      "kind": "coordination",
      "links": [
        {
          "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
          "about": "both wallets entered the same coins within a few slots of each other, more often than chance allows",
          "alternative": "both may react to the same public signal (a launch, a listing, a post) with fast tools; timing shows coordination, never one owner",
          "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
          "base_rate": null,
          "channel": "coordination",
          "claim": "coordination, not ownership",
          "coins": [
            "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
            "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
            "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
            "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
            "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
            "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
            "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
            "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
            "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
            "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
          ],
          "coins_count": 10,
          "error_rate": {
            "value": null,
            "words": "not yet measured"
          },
          "evidence": [
            "abababababababababababababababababababababababababababababababab"
          ],
          "family": "timing",
          "found": null,
          "internal": true,
          "method": "co_trading",
          "path": null,
          "statistic": {
            "a_first": 0,
            "b_first": 0,
            "delta_slots": 2,
            "expected": 1.5,
            "p": 5.918445352826328e-09,
            "q": 1.1836890705652656e-08,
            "same_slot": 10,
            "shared_coins": 10,
            "stratum": 1,
            "support": 10,
            "survives_any_coin": true
          },
          "strength": "strong",
          "tier": "behaviour",
          "txs": [
            "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
            "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
            "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
            "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
            "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa",
            "4V6mkj6fqXEeE8E5d2cC3HXHLCbw2gAMMzunnuwf6VyDxmmQmA3CkRBWeCwozatRFMfZApscbiRoefBmJgHKqr9B",
            "4nzUg2kjj83Acc2o8MjpUpiA6M3a6VLsJKt9ET7iPyL9KZP1bP3pv2Kk4z5qpLvDUfQbcspp17WKvPxZveM89eho",
            "5CSXJbtFZfXEaXpPCNQVpWJu3ea4GRDxVCMXTPnicfYKR4KzMVvHfy4XeCQzuYCF9KPTTVUzwVaz9g5pyeCnX5Mg",
            "5GvGaEeMfgCVVmJ9SrRJn8Qj3McRi12aQrU8ab9ourqbPKzNGAzzagpQg3qyrDkhdqMi9aEngSgB9zgKtpbLLwbM",
            "5XCKdVpUYcNcKNZog6hwR2JFkgsw2PiL9rarqaEdXzG3EZaW3Y4mo93FKiYzZXtpAqUyFXf9wEsStr4hVraX2en2",
            "5urAAhSQF25GEzmCgWXLNryknZcHQv8hpn8UBnhFKdvkxHVUwFnb5b3SyVWSF7K9xxtjLSqbjJMA3ub4VvVdrBnq",
            "6wjDCfDU6dS9AEoLWt6C3HP59cLrtJotLkbbFLojSGco1ZwqPJJF4maty25VvCpi9WSeYaFFNnjBvnmkZK3Wsvz",
            "7eWinWZemB5wqCXpDxxQ8Gu1QsLVpuaFUJHKuwf9qA8B84YeExRKt28GeiGV2Ps6VkWEibADZmWExv7ahqXEtEC",
            "PvUwSS3HJTSxXNP9QrcaQ2o916c1kQH68xNABiGr64nR69k1KuqtmdjNrGNSBbKaLkqGjcQpoWRNAKXP7BHe1Uc",
            "TBN6r6vV6aWr6tyFXTXDq8xwApj3ngqz8rzUpzG4LbXaKwXBc4pcEQSQdp768htPvmhWwMj345cZRNvpewHYPBs",
            "qhubHWFnAb62vWz5T52CeEKS1WpiAhcmRA1tCZqFgVbqnKSkSY5VhgZZAs6NQZioTDzH3BkNgddCDCcyimN24WQ"
          ],
          "type": "co_entry",
          "via": null,
          "via_checked": null,
          "words": "7por…TeaQ and 7ktZ…iKFh entered 10 of the 10 coins both traded within 2 slots of each other (chance alone: about 1.5; 30 coins read)"
        },
        {
          "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
          "about": "one wallet traded the same coins within a lag of the other (seconds to minutes, not the same moment), in more coins than the coins' own crowds and the wallets' own timing allow",
          "alternative": "both may react, with different delays, to the same signals (a post, an alert, a price move) without acting together",
          "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
          "base_rate": null,
          "channel": "coordination",
          "claim": "coordination, not ownership",
          "coins": [
            "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
            "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
            "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
            "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
            "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
            "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
            "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
            "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
            "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
            "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
          ],
          "coins_count": 10,
          "error_rate": {
            "value": null,
            "words": "not yet measured"
          },
          "evidence": [
            "abababababababababababababababababababababababababababababababab"
          ],
          "family": "timing",
          "found": null,
          "internal": true,
          "method": "excitation",
          "path": null,
          "statistic": {
            "a_first": 0,
            "b_first": 0,
            "delta_slots": 13,
            "expected": 1.03,
            "p": 5.120000000000003e-10,
            "q": 1.0240000000000006e-09,
            "same_slot": 10,
            "shared_coins": 10,
            "stratum": 1,
            "support": 10,
            "survives_any_coin": true
          },
          "strength": "moderate",
          "tier": "behaviour",
          "txs": [
            "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
            "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
            "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
            "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
            "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa",
            "4V6mkj6fqXEeE8E5d2cC3HXHLCbw2gAMMzunnuwf6VyDxmmQmA3CkRBWeCwozatRFMfZApscbiRoefBmJgHKqr9B",
            "4nzUg2kjj83Acc2o8MjpUpiA6M3a6VLsJKt9ET7iPyL9KZP1bP3pv2Kk4z5qpLvDUfQbcspp17WKvPxZveM89eho",
            "5CSXJbtFZfXEaXpPCNQVpWJu3ea4GRDxVCMXTPnicfYKR4KzMVvHfy4XeCQzuYCF9KPTTVUzwVaz9g5pyeCnX5Mg",
            "5GvGaEeMfgCVVmJ9SrRJn8Qj3McRi12aQrU8ab9ourqbPKzNGAzzagpQg3qyrDkhdqMi9aEngSgB9zgKtpbLLwbM",
            "5XCKdVpUYcNcKNZog6hwR2JFkgsw2PiL9rarqaEdXzG3EZaW3Y4mo93FKiYzZXtpAqUyFXf9wEsStr4hVraX2en2",
            "5urAAhSQF25GEzmCgWXLNryknZcHQv8hpn8UBnhFKdvkxHVUwFnb5b3SyVWSF7K9xxtjLSqbjJMA3ub4VvVdrBnq",
            "6wjDCfDU6dS9AEoLWt6C3HP59cLrtJotLkbbFLojSGco1ZwqPJJF4maty25VvCpi9WSeYaFFNnjBvnmkZK3Wsvz",
            "7eWinWZemB5wqCXpDxxQ8Gu1QsLVpuaFUJHKuwf9qA8B84YeExRKt28GeiGV2Ps6VkWEibADZmWExv7ahqXEtEC",
            "PvUwSS3HJTSxXNP9QrcaQ2o916c1kQH68xNABiGr64nR69k1KuqtmdjNrGNSBbKaLkqGjcQpoWRNAKXP7BHe1Uc",
            "TBN6r6vV6aWr6tyFXTXDq8xwApj3ngqz8rzUpzG4LbXaKwXBc4pcEQSQdp768htPvmhWwMj345cZRNvpewHYPBs",
            "qhubHWFnAb62vWz5T52CeEKS1WpiAhcmRA1tCZqFgVbqnKSkSY5VhgZZAs6NQZioTDzH3BkNgddCDCcyimN24WQ"
          ],
          "type": "co_excite",
          "via": null,
          "via_checked": null,
          "words": "7por…TeaQ and 7ktZ…iKFh traded 10 of the 10 coins both traded within 5 s of each other (chance alone: about 1.0; 30 coins read)"
        },
        {
          "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
          "about": "both wallets played the same coins the same uncommon way (entry timing, size, buys, exit timing, gain, share sold), more often than the coins' crowds and their own habits allow",
          "alternative": "the same trading app or strategy, set up the same way by different people",
          "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
          "base_rate": null,
          "channel": "coordination",
          "claim": "coordination, not ownership",
          "coins": [
            "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
            "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
            "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
            "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
            "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
            "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
            "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
            "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
            "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
            "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
          ],
          "coins_count": 10,
          "error_rate": {
            "value": null,
            "words": "not yet measured"
          },
          "evidence": [
            "abababababababababababababababababababababababababababababababab"
          ],
          "family": "playbook",
          "found": null,
          "internal": true,
          "method": "playbooks",
          "path": null,
          "statistic": {
            "a_first": 0,
            "b_first": 0,
            "delta_slots": 0,
            "expected": 4.42,
            "p": 0.00028233890675201026,
            "q": 0.0005646778135040205,
            "same_slot": 0,
            "shared_coins": 10,
            "stratum": 1,
            "support": 10,
            "survives_any_coin": true
          },
          "strength": "moderate",
          "tier": "behaviour",
          "txs": [
            "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
            "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
            "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
            "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
            "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa",
            "4V6mkj6fqXEeE8E5d2cC3HXHLCbw2gAMMzunnuwf6VyDxmmQmA3CkRBWeCwozatRFMfZApscbiRoefBmJgHKqr9B",
            "4nzUg2kjj83Acc2o8MjpUpiA6M3a6VLsJKt9ET7iPyL9KZP1bP3pv2Kk4z5qpLvDUfQbcspp17WKvPxZveM89eho",
            "5CSXJbtFZfXEaXpPCNQVpWJu3ea4GRDxVCMXTPnicfYKR4KzMVvHfy4XeCQzuYCF9KPTTVUzwVaz9g5pyeCnX5Mg",
            "5GvGaEeMfgCVVmJ9SrRJn8Qj3McRi12aQrU8ab9ourqbPKzNGAzzagpQg3qyrDkhdqMi9aEngSgB9zgKtpbLLwbM",
            "5XCKdVpUYcNcKNZog6hwR2JFkgsw2PiL9rarqaEdXzG3EZaW3Y4mo93FKiYzZXtpAqUyFXf9wEsStr4hVraX2en2",
            "5urAAhSQF25GEzmCgWXLNryknZcHQv8hpn8UBnhFKdvkxHVUwFnb5b3SyVWSF7K9xxtjLSqbjJMA3ub4VvVdrBnq",
            "6wjDCfDU6dS9AEoLWt6C3HP59cLrtJotLkbbFLojSGco1ZwqPJJF4maty25VvCpi9WSeYaFFNnjBvnmkZK3Wsvz",
            "7eWinWZemB5wqCXpDxxQ8Gu1QsLVpuaFUJHKuwf9qA8B84YeExRKt28GeiGV2Ps6VkWEibADZmWExv7ahqXEtEC",
            "PvUwSS3HJTSxXNP9QrcaQ2o916c1kQH68xNABiGr64nR69k1KuqtmdjNrGNSBbKaLkqGjcQpoWRNAKXP7BHe1Uc",
            "TBN6r6vV6aWr6tyFXTXDq8xwApj3ngqz8rzUpzG4LbXaKwXBc4pcEQSQdp768htPvmhWwMj345cZRNvpewHYPBs",
            "qhubHWFnAb62vWz5T52CeEKS1WpiAhcmRA1tCZqFgVbqnKSkSY5VhgZZAs6NQZioTDzH3BkNgddCDCcyimN24WQ"
          ],
          "type": "same_playbook",
          "via": null,
          "via_checked": null,
          "words": "7por…TeaQ and 7ktZ…iKFh played 10 of the same coins the same uncommon way"
        },
        {
          "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
          "about": "both wallets' trades were sent with the same uncommon settings (compute limit and price, tip, programs, how token accounts were opened)",
          "alternative": "wallets set up with the same trading software and the same custom settings",
          "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
          "base_rate": 2,
          "channel": "coordination",
          "claim": "coordination, not ownership",
          "coins": [
            "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
          ],
          "coins_count": 1,
          "error_rate": {
            "value": null,
            "words": "not yet measured"
          },
          "evidence": [
            "cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd"
          ],
          "family": "settings",
          "found": null,
          "internal": true,
          "method": "fingerprints",
          "path": null,
          "statistic": null,
          "strength": "moderate",
          "tier": "behaviour",
          "txs": [
            "4fFhrWA3xL89NuPV9wNbvPNZjbHTWa58A3MRTLSTzq9q1XeVxFN9KGGNbyULwym9ZZuS77LbJaZ2wabJXPgckm8q",
            "5gY84bkYamey3eQ9JKyKPeTtS69L42d6CZq6nucCtctWnGLgKMmToKZYrStH6tzfeub3VDqyzQsgJMetTy3j2Ytj"
          ],
          "type": "same_settings",
          "via": null,
          "via_checked": null,
          "words": "7por…TeaQ and 7ktZ…iKFh sent trades with the same uncommon settings (2 wallets use it)"
        },
        {
          "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
          "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
          "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
          "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
          "base_rate": null,
          "channel": "coordination",
          "claim": "coordination, not ownership",
          "coins": [
            "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
            "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
            "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
            "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
            "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
            "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
            "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
            "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
            "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
            "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
          ],
          "coins_count": 10,
          "error_rate": {
            "value": null,
            "words": "not yet measured"
          },
          "evidence": [
            "abababababababababababababababababababababababababababababababab"
          ],
          "family": "overlap",
          "found": null,
          "internal": true,
          "method": "overlap",
          "path": null,
          "statistic": {
            "a_first": 0,
            "b_first": 0,
            "delta_slots": 0,
            "expected": 1.8,
            "p": 0.006978003025527424,
            "q": 0.006978003025527424,
            "same_slot": 0,
            "shared_coins": 10,
            "stratum": 1,
            "support": 10,
            "survives_any_coin": false
          },
          "strength": "weak",
          "tier": "behaviour",
          "txs": [
            "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
            "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
            "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
            "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
            "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa",
            "4V6mkj6fqXEeE8E5d2cC3HXHLCbw2gAMMzunnuwf6VyDxmmQmA3CkRBWeCwozatRFMfZApscbiRoefBmJgHKqr9B",
            "4nzUg2kjj83Acc2o8MjpUpiA6M3a6VLsJKt9ET7iPyL9KZP1bP3pv2Kk4z5qpLvDUfQbcspp17WKvPxZveM89eho",
            "5CSXJbtFZfXEaXpPCNQVpWJu3ea4GRDxVCMXTPnicfYKR4KzMVvHfy4XeCQzuYCF9KPTTVUzwVaz9g5pyeCnX5Mg",
            "5GvGaEeMfgCVVmJ9SrRJn8Qj3McRi12aQrU8ab9ourqbPKzNGAzzagpQg3qyrDkhdqMi9aEngSgB9zgKtpbLLwbM",
            "5XCKdVpUYcNcKNZog6hwR2JFkgsw2PiL9rarqaEdXzG3EZaW3Y4mo93FKiYzZXtpAqUyFXf9wEsStr4hVraX2en2",
            "5urAAhSQF25GEzmCgWXLNryknZcHQv8hpn8UBnhFKdvkxHVUwFnb5b3SyVWSF7K9xxtjLSqbjJMA3ub4VvVdrBnq",
            "6wjDCfDU6dS9AEoLWt6C3HP59cLrtJotLkbbFLojSGco1ZwqPJJF4maty25VvCpi9WSeYaFFNnjBvnmkZK3Wsvz",
            "7eWinWZemB5wqCXpDxxQ8Gu1QsLVpuaFUJHKuwf9qA8B84YeExRKt28GeiGV2Ps6VkWEibADZmWExv7ahqXEtEC",
            "PvUwSS3HJTSxXNP9QrcaQ2o916c1kQH68xNABiGr64nR69k1KuqtmdjNrGNSBbKaLkqGjcQpoWRNAKXP7BHe1Uc",
            "TBN6r6vV6aWr6tyFXTXDq8xwApj3ngqz8rzUpzG4LbXaKwXBc4pcEQSQdp768htPvmhWwMj345cZRNvpewHYPBs",
            "qhubHWFnAb62vWz5T52CeEKS1WpiAhcmRA1tCZqFgVbqnKSkSY5VhgZZAs6NQZioTDzH3BkNgddCDCcyimN24WQ"
          ],
          "type": "rare_overlap",
          "via": null,
          "via_checked": null,
          "words": "7por…TeaQ and 7ktZ…iKFh both traded 10 uncommon coins over 2 days (the rarest traded by 8 wallets)"
        }
      ],
      "links_shown": 5,
      "members": [
        "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
        "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
      ],
      "robustness": 1.0,
      "robustness_words": "holds with any one piece of its evidence left out",
      "size": 2,
      "strength": "strong",
      "types": [
        "co_entry",
        "co_excite",
        "rare_overlap",
        "same_playbook",
        "same_settings"
      ],
      "words": "2 wallets moving together: trading the same uncommon coins, playing coins the same way, the same uncommon trade settings and entering or selling the same coins within moments, across 10 coins (coordination, not ownership)"
    }
  ],
  "internal": true,
  "kind": "wallet",
  "links": [
    {
      "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
      "about": "both wallets entered the same coins within a few slots of each other, more often than chance allows",
      "alternative": "both may react to the same public signal (a launch, a listing, a post) with fast tools; timing shows coordination, never one owner",
      "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
        "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
        "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
        "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
        "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_count": 10,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "timing",
      "found": null,
      "internal": true,
      "method": "co_trading",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 2,
        "expected": 1.5,
        "p": 5.918445352826328e-09,
        "q": 1.1836890705652656e-08,
        "same_slot": 10,
        "shared_coins": 10,
        "stratum": 1,
        "support": 10,
        "survives_any_coin": true
      },
      "strength": "strong",
      "tier": "behaviour",
      "txs": [
        "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
        "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
        "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
        "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
        "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa",
        "4V6mkj6fqXEeE8E5d2cC3HXHLCbw2gAMMzunnuwf6VyDxmmQmA3CkRBWeCwozatRFMfZApscbiRoefBmJgHKqr9B",
        "4nzUg2kjj83Acc2o8MjpUpiA6M3a6VLsJKt9ET7iPyL9KZP1bP3pv2Kk4z5qpLvDUfQbcspp17WKvPxZveM89eho",
        "5CSXJbtFZfXEaXpPCNQVpWJu3ea4GRDxVCMXTPnicfYKR4KzMVvHfy4XeCQzuYCF9KPTTVUzwVaz9g5pyeCnX5Mg",
        "5GvGaEeMfgCVVmJ9SrRJn8Qj3McRi12aQrU8ab9ourqbPKzNGAzzagpQg3qyrDkhdqMi9aEngSgB9zgKtpbLLwbM",
        "5XCKdVpUYcNcKNZog6hwR2JFkgsw2PiL9rarqaEdXzG3EZaW3Y4mo93FKiYzZXtpAqUyFXf9wEsStr4hVraX2en2",
        "5urAAhSQF25GEzmCgWXLNryknZcHQv8hpn8UBnhFKdvkxHVUwFnb5b3SyVWSF7K9xxtjLSqbjJMA3ub4VvVdrBnq",
        "6wjDCfDU6dS9AEoLWt6C3HP59cLrtJotLkbbFLojSGco1ZwqPJJF4maty25VvCpi9WSeYaFFNnjBvnmkZK3Wsvz",
        "7eWinWZemB5wqCXpDxxQ8Gu1QsLVpuaFUJHKuwf9qA8B84YeExRKt28GeiGV2Ps6VkWEibADZmWExv7ahqXEtEC",
        "PvUwSS3HJTSxXNP9QrcaQ2o916c1kQH68xNABiGr64nR69k1KuqtmdjNrGNSBbKaLkqGjcQpoWRNAKXP7BHe1Uc",
        "TBN6r6vV6aWr6tyFXTXDq8xwApj3ngqz8rzUpzG4LbXaKwXBc4pcEQSQdp768htPvmhWwMj345cZRNvpewHYPBs",
        "qhubHWFnAb62vWz5T52CeEKS1WpiAhcmRA1tCZqFgVbqnKSkSY5VhgZZAs6NQZioTDzH3BkNgddCDCcyimN24WQ"
      ],
      "type": "co_entry",
      "via": null,
      "via_checked": null,
      "words": "7por…TeaQ and 7ktZ…iKFh entered 10 of the 10 coins both traded within 2 slots of each other (chance alone: about 1.5; 30 coins read)"
    },
    {
      "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
      "about": "one wallet traded the same coins within a lag of the other (seconds to minutes, not the same moment), in more coins than the coins' own crowds and the wallets' own timing allow",
      "alternative": "both may react, with different delays, to the same signals (a post, an alert, a price move) without acting together",
      "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
        "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
        "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
        "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
        "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_count": 10,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "timing",
      "found": null,
      "internal": true,
      "method": "excitation",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 13,
        "expected": 1.03,
        "p": 5.120000000000003e-10,
        "q": 1.0240000000000006e-09,
        "same_slot": 10,
        "shared_coins": 10,
        "stratum": 1,
        "support": 10,
        "survives_any_coin": true
      },
      "strength": "moderate",
      "tier": "behaviour",
      "txs": [
        "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
        "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
        "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
        "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
        "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa",
        "4V6mkj6fqXEeE8E5d2cC3HXHLCbw2gAMMzunnuwf6VyDxmmQmA3CkRBWeCwozatRFMfZApscbiRoefBmJgHKqr9B",
        "4nzUg2kjj83Acc2o8MjpUpiA6M3a6VLsJKt9ET7iPyL9KZP1bP3pv2Kk4z5qpLvDUfQbcspp17WKvPxZveM89eho",
        "5CSXJbtFZfXEaXpPCNQVpWJu3ea4GRDxVCMXTPnicfYKR4KzMVvHfy4XeCQzuYCF9KPTTVUzwVaz9g5pyeCnX5Mg",
        "5GvGaEeMfgCVVmJ9SrRJn8Qj3McRi12aQrU8ab9ourqbPKzNGAzzagpQg3qyrDkhdqMi9aEngSgB9zgKtpbLLwbM",
        "5XCKdVpUYcNcKNZog6hwR2JFkgsw2PiL9rarqaEdXzG3EZaW3Y4mo93FKiYzZXtpAqUyFXf9wEsStr4hVraX2en2",
        "5urAAhSQF25GEzmCgWXLNryknZcHQv8hpn8UBnhFKdvkxHVUwFnb5b3SyVWSF7K9xxtjLSqbjJMA3ub4VvVdrBnq",
        "6wjDCfDU6dS9AEoLWt6C3HP59cLrtJotLkbbFLojSGco1ZwqPJJF4maty25VvCpi9WSeYaFFNnjBvnmkZK3Wsvz",
        "7eWinWZemB5wqCXpDxxQ8Gu1QsLVpuaFUJHKuwf9qA8B84YeExRKt28GeiGV2Ps6VkWEibADZmWExv7ahqXEtEC",
        "PvUwSS3HJTSxXNP9QrcaQ2o916c1kQH68xNABiGr64nR69k1KuqtmdjNrGNSBbKaLkqGjcQpoWRNAKXP7BHe1Uc",
        "TBN6r6vV6aWr6tyFXTXDq8xwApj3ngqz8rzUpzG4LbXaKwXBc4pcEQSQdp768htPvmhWwMj345cZRNvpewHYPBs",
        "qhubHWFnAb62vWz5T52CeEKS1WpiAhcmRA1tCZqFgVbqnKSkSY5VhgZZAs6NQZioTDzH3BkNgddCDCcyimN24WQ"
      ],
      "type": "co_excite",
      "via": null,
      "via_checked": null,
      "words": "7por…TeaQ and 7ktZ…iKFh traded 10 of the 10 coins both traded within 5 s of each other (chance alone: about 1.0; 30 coins read)"
    },
    {
      "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
      "about": "both wallets played the same coins the same uncommon way (entry timing, size, buys, exit timing, gain, share sold), more often than the coins' crowds and their own habits allow",
      "alternative": "the same trading app or strategy, set up the same way by different people",
      "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
        "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
        "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
        "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
        "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_count": 10,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "playbook",
      "found": null,
      "internal": true,
      "method": "playbooks",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 0,
        "expected": 4.42,
        "p": 0.00028233890675201026,
        "q": 0.0005646778135040205,
        "same_slot": 0,
        "shared_coins": 10,
        "stratum": 1,
        "support": 10,
        "survives_any_coin": true
      },
      "strength": "moderate",
      "tier": "behaviour",
      "txs": [
        "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
        "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
        "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
        "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
        "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa",
        "4V6mkj6fqXEeE8E5d2cC3HXHLCbw2gAMMzunnuwf6VyDxmmQmA3CkRBWeCwozatRFMfZApscbiRoefBmJgHKqr9B",
        "4nzUg2kjj83Acc2o8MjpUpiA6M3a6VLsJKt9ET7iPyL9KZP1bP3pv2Kk4z5qpLvDUfQbcspp17WKvPxZveM89eho",
        "5CSXJbtFZfXEaXpPCNQVpWJu3ea4GRDxVCMXTPnicfYKR4KzMVvHfy4XeCQzuYCF9KPTTVUzwVaz9g5pyeCnX5Mg",
        "5GvGaEeMfgCVVmJ9SrRJn8Qj3McRi12aQrU8ab9ourqbPKzNGAzzagpQg3qyrDkhdqMi9aEngSgB9zgKtpbLLwbM",
        "5XCKdVpUYcNcKNZog6hwR2JFkgsw2PiL9rarqaEdXzG3EZaW3Y4mo93FKiYzZXtpAqUyFXf9wEsStr4hVraX2en2",
        "5urAAhSQF25GEzmCgWXLNryknZcHQv8hpn8UBnhFKdvkxHVUwFnb5b3SyVWSF7K9xxtjLSqbjJMA3ub4VvVdrBnq",
        "6wjDCfDU6dS9AEoLWt6C3HP59cLrtJotLkbbFLojSGco1ZwqPJJF4maty25VvCpi9WSeYaFFNnjBvnmkZK3Wsvz",
        "7eWinWZemB5wqCXpDxxQ8Gu1QsLVpuaFUJHKuwf9qA8B84YeExRKt28GeiGV2Ps6VkWEibADZmWExv7ahqXEtEC",
        "PvUwSS3HJTSxXNP9QrcaQ2o916c1kQH68xNABiGr64nR69k1KuqtmdjNrGNSBbKaLkqGjcQpoWRNAKXP7BHe1Uc",
        "TBN6r6vV6aWr6tyFXTXDq8xwApj3ngqz8rzUpzG4LbXaKwXBc4pcEQSQdp768htPvmhWwMj345cZRNvpewHYPBs",
        "qhubHWFnAb62vWz5T52CeEKS1WpiAhcmRA1tCZqFgVbqnKSkSY5VhgZZAs6NQZioTDzH3BkNgddCDCcyimN24WQ"
      ],
      "type": "same_playbook",
      "via": null,
      "via_checked": null,
      "words": "7por…TeaQ and 7ktZ…iKFh played 10 of the same coins the same uncommon way"
    },
    {
      "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
      "about": "both wallets' trades were sent with the same uncommon settings (compute limit and price, tip, programs, how token accounts were opened)",
      "alternative": "wallets set up with the same trading software and the same custom settings",
      "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
      "base_rate": 2,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_count": 1,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd"
      ],
      "family": "settings",
      "found": null,
      "internal": true,
      "method": "fingerprints",
      "path": null,
      "statistic": null,
      "strength": "moderate",
      "tier": "behaviour",
      "txs": [
        "4fFhrWA3xL89NuPV9wNbvPNZjbHTWa58A3MRTLSTzq9q1XeVxFN9KGGNbyULwym9ZZuS77LbJaZ2wabJXPgckm8q",
        "5gY84bkYamey3eQ9JKyKPeTtS69L42d6CZq6nucCtctWnGLgKMmToKZYrStH6tzfeub3VDqyzQsgJMetTy3j2Ytj"
      ],
      "type": "same_settings",
      "via": null,
      "via_checked": null,
      "words": "7por…TeaQ and 7ktZ…iKFh sent trades with the same uncommon settings (2 wallets use it)"
    },
    {
      "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
      "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
      "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
      "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
        "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
        "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
        "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
        "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_count": 10,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "overlap",
      "found": null,
      "internal": true,
      "method": "overlap",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 0,
        "expected": 1.8,
        "p": 0.006978003025527424,
        "q": 0.006978003025527424,
        "same_slot": 0,
        "shared_coins": 10,
        "stratum": 1,
        "support": 10,
        "survives_any_coin": false
      },
      "strength": "weak",
      "tier": "behaviour",
      "txs": [
        "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
        "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
        "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
        "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
        "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa",
        "4V6mkj6fqXEeE8E5d2cC3HXHLCbw2gAMMzunnuwf6VyDxmmQmA3CkRBWeCwozatRFMfZApscbiRoefBmJgHKqr9B",
        "4nzUg2kjj83Acc2o8MjpUpiA6M3a6VLsJKt9ET7iPyL9KZP1bP3pv2Kk4z5qpLvDUfQbcspp17WKvPxZveM89eho",
        "5CSXJbtFZfXEaXpPCNQVpWJu3ea4GRDxVCMXTPnicfYKR4KzMVvHfy4XeCQzuYCF9KPTTVUzwVaz9g5pyeCnX5Mg",
        "5GvGaEeMfgCVVmJ9SrRJn8Qj3McRi12aQrU8ab9ourqbPKzNGAzzagpQg3qyrDkhdqMi9aEngSgB9zgKtpbLLwbM",
        "5XCKdVpUYcNcKNZog6hwR2JFkgsw2PiL9rarqaEdXzG3EZaW3Y4mo93FKiYzZXtpAqUyFXf9wEsStr4hVraX2en2",
        "5urAAhSQF25GEzmCgWXLNryknZcHQv8hpn8UBnhFKdvkxHVUwFnb5b3SyVWSF7K9xxtjLSqbjJMA3ub4VvVdrBnq",
        "6wjDCfDU6dS9AEoLWt6C3HP59cLrtJotLkbbFLojSGco1ZwqPJJF4maty25VvCpi9WSeYaFFNnjBvnmkZK3Wsvz",
        "7eWinWZemB5wqCXpDxxQ8Gu1QsLVpuaFUJHKuwf9qA8B84YeExRKt28GeiGV2Ps6VkWEibADZmWExv7ahqXEtEC",
        "PvUwSS3HJTSxXNP9QrcaQ2o916c1kQH68xNABiGr64nR69k1KuqtmdjNrGNSBbKaLkqGjcQpoWRNAKXP7BHe1Uc",
        "TBN6r6vV6aWr6tyFXTXDq8xwApj3ngqz8rzUpzG4LbXaKwXBc4pcEQSQdp768htPvmhWwMj345cZRNvpewHYPBs",
        "qhubHWFnAb62vWz5T52CeEKS1WpiAhcmRA1tCZqFgVbqnKSkSY5VhgZZAs6NQZioTDzH3BkNgddCDCcyimN24WQ"
      ],
      "type": "rare_overlap",
      "via": null,
      "via_checked": null,
      "words": "7por…TeaQ and 7ktZ…iKFh both traded 10 uncommon coins over 2 days (the rarest traded by 8 wallets)"
    }
  ],
  "ownership_map": [],
  "role": "holder",
  "role_words": "bought in graduates' first minutes and mostly didn't sell within them",
  "roles": [],
  "run": {
    "built_at": "2026-12-20T12:00:00Z",
    "coins": 30,
    "from": "2026-12-06T12:00:00Z",
    "id": 1,
    "method": "ownership/2.1",
    "to": "2026-12-20T12:00:00Z",
    "wallets": 30
  },
  "short": "7ktZ…iKFh",
  "sources": [
    "solana"
  ],
  "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
  "words": {
    "headline": "7ktZ…iKFh traded 10 graduates in their first minutes (60 days read): 10 buys, 0 sells; bought in graduates' first minutes and mostly didn't sell within them; in 1 group.",
    "notes": [
      "Internal view: behavioural links below are not shown publicly yet.",
      "Moving together is coordination, not ownership: wallets that act at the same moments may be run by different people using the same tools or reacting to the same signal. One owner is said only when a paper trail (funding, transfers, transactions signed together, a lookup table one controls) backs it."
    ]
  }
} as const

/** X's page once public_links is on and both its link types are validated: its group moving together. */
export const walletPublic = {
  "activity": {
    "buys": 10,
    "coins": 10,
    "days": 60,
    "first_at": "2026-12-19T05:01:20Z",
    "last_at": "2026-12-20T08:07:59.600Z",
    "paid_by_others": 0,
    "paid_for_others": 0,
    "recent": [
      {
        "buys": 1,
        "created": false,
        "first_buy_offset_slots": 1199,
        "first_sell_offset_slots": null,
        "graduated_at": "2026-12-20T08:00:00Z",
        "mint": "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "sells": 0,
        "sol_in": 0.1,
        "sol_out": 0.0,
        "symbol": "C27"
      },
      {
        "buys": 1,
        "created": false,
        "first_buy_offset_slots": 1088,
        "first_sell_offset_slots": null,
        "graduated_at": "2026-12-20T05:00:00Z",
        "mint": "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
        "sells": 0,
        "sol_in": 0.1,
        "sol_out": 0.0,
        "symbol": "C24"
      },
      {
        "buys": 1,
        "created": false,
        "first_buy_offset_slots": 977,
        "first_sell_offset_slots": null,
        "graduated_at": "2026-12-20T02:00:00Z",
        "mint": "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
        "sells": 0,
        "sol_in": 0.1,
        "sol_out": 0.0,
        "symbol": "C21"
      },
      {
        "buys": 1,
        "created": false,
        "first_buy_offset_slots": 866,
        "first_sell_offset_slots": null,
        "graduated_at": "2026-12-19T23:00:00Z",
        "mint": "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
        "sells": 0,
        "sol_in": 0.1,
        "sol_out": 0.0,
        "symbol": "C18"
      },
      {
        "buys": 1,
        "created": false,
        "first_buy_offset_slots": 755,
        "first_sell_offset_slots": null,
        "graduated_at": "2026-12-19T20:00:00Z",
        "mint": "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "sells": 0,
        "sol_in": 0.1,
        "sol_out": 0.0,
        "symbol": "C15"
      },
      {
        "buys": 1,
        "created": false,
        "first_buy_offset_slots": 644,
        "first_sell_offset_slots": null,
        "graduated_at": "2026-12-19T17:00:00Z",
        "mint": "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
        "sells": 0,
        "sol_in": 0.1,
        "sol_out": 0.0,
        "symbol": "C12"
      },
      {
        "buys": 1,
        "created": false,
        "first_buy_offset_slots": 533,
        "first_sell_offset_slots": null,
        "graduated_at": "2026-12-19T14:00:00Z",
        "mint": "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
        "sells": 0,
        "sol_in": 0.1,
        "sol_out": 0.0,
        "symbol": "C9"
      },
      {
        "buys": 1,
        "created": false,
        "first_buy_offset_slots": 422,
        "first_sell_offset_slots": null,
        "graduated_at": "2026-12-19T11:00:00Z",
        "mint": "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
        "sells": 0,
        "sol_in": 0.1,
        "sol_out": 0.0,
        "symbol": "C6"
      },
      {
        "buys": 1,
        "created": false,
        "first_buy_offset_slots": 311,
        "first_sell_offset_slots": null,
        "graduated_at": "2026-12-19T08:00:00Z",
        "mint": "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
        "sells": 0,
        "sol_in": 0.1,
        "sol_out": 0.0,
        "symbol": "C3"
      },
      {
        "buys": 1,
        "created": false,
        "first_buy_offset_slots": 200,
        "first_sell_offset_slots": null,
        "graduated_at": "2026-12-19T05:00:00Z",
        "mint": "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5",
        "sells": 0,
        "sol_in": 0.1,
        "sol_out": 0.0,
        "symbol": "C0"
      }
    ],
    "sells": 0,
    "sol_in": 1.0,
    "sol_out": 0.0
  },
  "behaviour": {
    "public": true,
    "shown": true,
    "unvalidated": false,
    "words": null
  },
  "coverage": {
    "words": "From graduates' early windows the brain read in the last 60 days (each pool's first minutes and each bonding curve's last minutes); trading outside them isn't seen."
  },
  "format": "ownership/2",
  "groups": [
    {
      "capped": false,
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
        "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
        "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
        "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
        "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_count": 10,
      "core": [
        "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
        "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
      ],
      "error_rate": {
        "co_entry": {
          "strong": {
            "base_rate": null,
            "measured_at": "2026-12-22T14:14:35.220858Z",
            "n": 200,
            "precision": 0.95,
            "value": 0.050000000000000044,
            "words": "at most 5.0% wrong in validation (200 pairs, measured 2026-12-22)"
          }
        },
        "co_excite": {
          "moderate": {
            "base_rate": null,
            "measured_at": "2026-12-22T14:14:35.500061Z",
            "n": 200,
            "precision": 0.92,
            "value": 0.07999999999999996,
            "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
          }
        },
        "rare_overlap": {
          "weak": {
            "base_rate": null,
            "measured_at": "2026-12-22T14:14:35.425587Z",
            "n": 200,
            "precision": 0.92,
            "value": 0.07999999999999996,
            "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
          }
        },
        "same_playbook": {
          "moderate": {
            "base_rate": null,
            "measured_at": "2026-12-22T14:14:35.444060Z",
            "n": 200,
            "precision": 0.92,
            "value": 0.07999999999999996,
            "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
          }
        },
        "same_settings": {
          "moderate": {
            "base_rate": null,
            "measured_at": "2026-12-22T14:14:35.388212Z",
            "n": 200,
            "precision": 0.93,
            "value": 0.06999999999999995,
            "words": "at most 7.0% wrong in validation (200 pairs, measured 2026-12-22)"
          }
        }
      },
      "families": [
        "overlap",
        "playbook",
        "settings",
        "timing"
      ],
      "id": "e0bb88848ed34851",
      "internal": false,
      "kind": "coordination",
      "links": [
        {
          "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
          "about": "both wallets entered the same coins within a few slots of each other, more often than chance allows",
          "alternative": "both may react to the same public signal (a launch, a listing, a post) with fast tools; timing shows coordination, never one owner",
          "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
          "base_rate": null,
          "channel": "coordination",
          "claim": "coordination, not ownership",
          "coins": [
            "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
            "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
            "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
            "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
            "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
            "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
            "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
            "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
            "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
            "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
          ],
          "coins_count": 10,
          "error_rate": {
            "base_rate": null,
            "measured_at": "2026-12-22T14:14:35.220858Z",
            "n": 200,
            "precision": 0.95,
            "value": 0.050000000000000044,
            "words": "at most 5.0% wrong in validation (200 pairs, measured 2026-12-22)"
          },
          "evidence": [
            "abababababababababababababababababababababababababababababababab"
          ],
          "family": "timing",
          "found": null,
          "internal": false,
          "method": "co_trading",
          "path": null,
          "statistic": {
            "a_first": 0,
            "b_first": 0,
            "delta_slots": 2,
            "expected": 1.5,
            "p": 5.918445352826328e-09,
            "q": 1.1836890705652656e-08,
            "same_slot": 10,
            "shared_coins": 10,
            "stratum": 1,
            "support": 10,
            "survives_any_coin": true
          },
          "strength": "strong",
          "tier": "behaviour",
          "txs": [
            "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
            "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
            "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
            "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
            "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
          ],
          "type": "co_entry",
          "via": null,
          "via_checked": null,
          "words": "7por…TeaQ and 7ktZ…iKFh entered 10 of the 10 coins both traded within 2 slots of each other (chance alone: about 1.5; 30 coins read)"
        },
        {
          "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
          "about": "one wallet traded the same coins within a lag of the other (seconds to minutes, not the same moment), in more coins than the coins' own crowds and the wallets' own timing allow",
          "alternative": "both may react, with different delays, to the same signals (a post, an alert, a price move) without acting together",
          "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
          "base_rate": null,
          "channel": "coordination",
          "claim": "coordination, not ownership",
          "coins": [
            "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
            "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
            "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
            "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
            "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
            "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
            "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
            "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
            "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
            "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
          ],
          "coins_count": 10,
          "error_rate": {
            "base_rate": null,
            "measured_at": "2026-12-22T14:14:35.500061Z",
            "n": 200,
            "precision": 0.92,
            "value": 0.07999999999999996,
            "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
          },
          "evidence": [
            "abababababababababababababababababababababababababababababababab"
          ],
          "family": "timing",
          "found": null,
          "internal": false,
          "method": "excitation",
          "path": null,
          "statistic": {
            "a_first": 0,
            "b_first": 0,
            "delta_slots": 13,
            "expected": 1.03,
            "p": 5.120000000000003e-10,
            "q": 1.0240000000000006e-09,
            "same_slot": 10,
            "shared_coins": 10,
            "stratum": 1,
            "support": 10,
            "survives_any_coin": true
          },
          "strength": "moderate",
          "tier": "behaviour",
          "txs": [
            "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
            "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
            "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
            "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
            "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
          ],
          "type": "co_excite",
          "via": null,
          "via_checked": null,
          "words": "7por…TeaQ and 7ktZ…iKFh traded 10 of the 10 coins both traded within 5 s of each other (chance alone: about 1.0; 30 coins read)"
        },
        {
          "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
          "about": "both wallets played the same coins the same uncommon way (entry timing, size, buys, exit timing, gain, share sold), more often than the coins' crowds and their own habits allow",
          "alternative": "the same trading app or strategy, set up the same way by different people",
          "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
          "base_rate": null,
          "channel": "coordination",
          "claim": "coordination, not ownership",
          "coins": [
            "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
            "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
            "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
            "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
            "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
            "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
            "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
            "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
            "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
            "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
          ],
          "coins_count": 10,
          "error_rate": {
            "base_rate": null,
            "measured_at": "2026-12-22T14:14:35.444060Z",
            "n": 200,
            "precision": 0.92,
            "value": 0.07999999999999996,
            "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
          },
          "evidence": [
            "abababababababababababababababababababababababababababababababab"
          ],
          "family": "playbook",
          "found": null,
          "internal": false,
          "method": "playbooks",
          "path": null,
          "statistic": {
            "a_first": 0,
            "b_first": 0,
            "delta_slots": 0,
            "expected": 4.42,
            "p": 0.00028233890675201026,
            "q": 0.0005646778135040205,
            "same_slot": 0,
            "shared_coins": 10,
            "stratum": 1,
            "support": 10,
            "survives_any_coin": true
          },
          "strength": "moderate",
          "tier": "behaviour",
          "txs": [
            "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
            "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
            "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
            "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
            "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
          ],
          "type": "same_playbook",
          "via": null,
          "via_checked": null,
          "words": "7por…TeaQ and 7ktZ…iKFh played 10 of the same coins the same uncommon way"
        },
        {
          "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
          "about": "both wallets' trades were sent with the same uncommon settings (compute limit and price, tip, programs, how token accounts were opened)",
          "alternative": "wallets set up with the same trading software and the same custom settings",
          "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
          "base_rate": 2,
          "channel": "coordination",
          "claim": "coordination, not ownership",
          "coins": [
            "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
          ],
          "coins_count": 1,
          "error_rate": {
            "base_rate": null,
            "measured_at": "2026-12-22T14:14:35.388212Z",
            "n": 200,
            "precision": 0.93,
            "value": 0.06999999999999995,
            "words": "at most 7.0% wrong in validation (200 pairs, measured 2026-12-22)"
          },
          "evidence": [
            "cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd"
          ],
          "family": "settings",
          "found": null,
          "internal": false,
          "method": "fingerprints",
          "path": null,
          "statistic": null,
          "strength": "moderate",
          "tier": "behaviour",
          "txs": [
            "4fFhrWA3xL89NuPV9wNbvPNZjbHTWa58A3MRTLSTzq9q1XeVxFN9KGGNbyULwym9ZZuS77LbJaZ2wabJXPgckm8q",
            "5gY84bkYamey3eQ9JKyKPeTtS69L42d6CZq6nucCtctWnGLgKMmToKZYrStH6tzfeub3VDqyzQsgJMetTy3j2Ytj"
          ],
          "type": "same_settings",
          "via": null,
          "via_checked": null,
          "words": "7por…TeaQ and 7ktZ…iKFh sent trades with the same uncommon settings (2 wallets use it)"
        },
        {
          "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
          "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
          "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
          "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
          "base_rate": null,
          "channel": "coordination",
          "claim": "coordination, not ownership",
          "coins": [
            "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
            "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
            "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
            "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
            "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
            "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
            "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
            "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
            "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
            "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
          ],
          "coins_count": 10,
          "error_rate": {
            "base_rate": null,
            "measured_at": "2026-12-22T14:14:35.425587Z",
            "n": 200,
            "precision": 0.92,
            "value": 0.07999999999999996,
            "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
          },
          "evidence": [
            "abababababababababababababababababababababababababababababababab"
          ],
          "family": "overlap",
          "found": null,
          "internal": false,
          "method": "overlap",
          "path": null,
          "statistic": {
            "a_first": 0,
            "b_first": 0,
            "delta_slots": 0,
            "expected": 1.8,
            "p": 0.006978003025527424,
            "q": 0.006978003025527424,
            "same_slot": 0,
            "shared_coins": 10,
            "stratum": 1,
            "support": 10,
            "survives_any_coin": false
          },
          "strength": "weak",
          "tier": "behaviour",
          "txs": [
            "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
            "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
            "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
            "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
            "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
          ],
          "type": "rare_overlap",
          "via": null,
          "via_checked": null,
          "words": "7por…TeaQ and 7ktZ…iKFh both traded 10 uncommon coins over 2 days (the rarest traded by 8 wallets)"
        }
      ],
      "links_shown": 5,
      "members": [
        "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
        "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
      ],
      "robustness": 1.0,
      "robustness_words": "holds with any one piece of its evidence left out",
      "size": 2,
      "strength": "strong",
      "types": [
        "co_entry",
        "co_excite",
        "rare_overlap",
        "same_playbook",
        "same_settings"
      ],
      "words": "2 wallets moving together: trading the same uncommon coins, playing coins the same way, the same uncommon trade settings and entering or selling the same coins within moments, across 10 coins (coordination, not ownership)"
    }
  ],
  "internal": false,
  "kind": "wallet",
  "links": [
    {
      "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
      "about": "both wallets entered the same coins within a few slots of each other, more often than chance allows",
      "alternative": "both may react to the same public signal (a launch, a listing, a post) with fast tools; timing shows coordination, never one owner",
      "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
        "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
        "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
        "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
        "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_count": 10,
      "error_rate": {
        "base_rate": null,
        "measured_at": "2026-12-22T14:14:35.220858Z",
        "n": 200,
        "precision": 0.95,
        "value": 0.050000000000000044,
        "words": "at most 5.0% wrong in validation (200 pairs, measured 2026-12-22)"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "timing",
      "found": null,
      "internal": false,
      "method": "co_trading",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 2,
        "expected": 1.5,
        "p": 5.918445352826328e-09,
        "q": 1.1836890705652656e-08,
        "same_slot": 10,
        "shared_coins": 10,
        "stratum": 1,
        "support": 10,
        "survives_any_coin": true
      },
      "strength": "strong",
      "tier": "behaviour",
      "txs": [
        "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
        "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
        "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
        "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
        "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
      ],
      "type": "co_entry",
      "via": null,
      "via_checked": null,
      "words": "7por…TeaQ and 7ktZ…iKFh entered 10 of the 10 coins both traded within 2 slots of each other (chance alone: about 1.5; 30 coins read)"
    },
    {
      "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
      "about": "one wallet traded the same coins within a lag of the other (seconds to minutes, not the same moment), in more coins than the coins' own crowds and the wallets' own timing allow",
      "alternative": "both may react, with different delays, to the same signals (a post, an alert, a price move) without acting together",
      "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
        "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
        "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
        "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
        "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_count": 10,
      "error_rate": {
        "base_rate": null,
        "measured_at": "2026-12-22T14:14:35.500061Z",
        "n": 200,
        "precision": 0.92,
        "value": 0.07999999999999996,
        "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "timing",
      "found": null,
      "internal": false,
      "method": "excitation",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 13,
        "expected": 1.03,
        "p": 5.120000000000003e-10,
        "q": 1.0240000000000006e-09,
        "same_slot": 10,
        "shared_coins": 10,
        "stratum": 1,
        "support": 10,
        "survives_any_coin": true
      },
      "strength": "moderate",
      "tier": "behaviour",
      "txs": [
        "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
        "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
        "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
        "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
        "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
      ],
      "type": "co_excite",
      "via": null,
      "via_checked": null,
      "words": "7por…TeaQ and 7ktZ…iKFh traded 10 of the 10 coins both traded within 5 s of each other (chance alone: about 1.0; 30 coins read)"
    },
    {
      "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
      "about": "both wallets played the same coins the same uncommon way (entry timing, size, buys, exit timing, gain, share sold), more often than the coins' crowds and their own habits allow",
      "alternative": "the same trading app or strategy, set up the same way by different people",
      "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
        "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
        "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
        "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
        "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_count": 10,
      "error_rate": {
        "base_rate": null,
        "measured_at": "2026-12-22T14:14:35.444060Z",
        "n": 200,
        "precision": 0.92,
        "value": 0.07999999999999996,
        "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "playbook",
      "found": null,
      "internal": false,
      "method": "playbooks",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 0,
        "expected": 4.42,
        "p": 0.00028233890675201026,
        "q": 0.0005646778135040205,
        "same_slot": 0,
        "shared_coins": 10,
        "stratum": 1,
        "support": 10,
        "survives_any_coin": true
      },
      "strength": "moderate",
      "tier": "behaviour",
      "txs": [
        "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
        "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
        "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
        "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
        "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
      ],
      "type": "same_playbook",
      "via": null,
      "via_checked": null,
      "words": "7por…TeaQ and 7ktZ…iKFh played 10 of the same coins the same uncommon way"
    },
    {
      "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
      "about": "both wallets' trades were sent with the same uncommon settings (compute limit and price, tip, programs, how token accounts were opened)",
      "alternative": "wallets set up with the same trading software and the same custom settings",
      "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
      "base_rate": 2,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_count": 1,
      "error_rate": {
        "base_rate": null,
        "measured_at": "2026-12-22T14:14:35.388212Z",
        "n": 200,
        "precision": 0.93,
        "value": 0.06999999999999995,
        "words": "at most 7.0% wrong in validation (200 pairs, measured 2026-12-22)"
      },
      "evidence": [
        "cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd"
      ],
      "family": "settings",
      "found": null,
      "internal": false,
      "method": "fingerprints",
      "path": null,
      "statistic": null,
      "strength": "moderate",
      "tier": "behaviour",
      "txs": [
        "4fFhrWA3xL89NuPV9wNbvPNZjbHTWa58A3MRTLSTzq9q1XeVxFN9KGGNbyULwym9ZZuS77LbJaZ2wabJXPgckm8q",
        "5gY84bkYamey3eQ9JKyKPeTtS69L42d6CZq6nucCtctWnGLgKMmToKZYrStH6tzfeub3VDqyzQsgJMetTy3j2Ytj"
      ],
      "type": "same_settings",
      "via": null,
      "via_checked": null,
      "words": "7por…TeaQ and 7ktZ…iKFh sent trades with the same uncommon settings (2 wallets use it)"
    },
    {
      "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
      "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
      "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
      "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
        "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
        "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
        "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
        "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_count": 10,
      "error_rate": {
        "base_rate": null,
        "measured_at": "2026-12-22T14:14:35.425587Z",
        "n": 200,
        "precision": 0.92,
        "value": 0.07999999999999996,
        "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "overlap",
      "found": null,
      "internal": false,
      "method": "overlap",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 0,
        "expected": 1.8,
        "p": 0.006978003025527424,
        "q": 0.006978003025527424,
        "same_slot": 0,
        "shared_coins": 10,
        "stratum": 1,
        "support": 10,
        "survives_any_coin": false
      },
      "strength": "weak",
      "tier": "behaviour",
      "txs": [
        "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
        "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
        "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
        "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
        "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
      ],
      "type": "rare_overlap",
      "via": null,
      "via_checked": null,
      "words": "7por…TeaQ and 7ktZ…iKFh both traded 10 uncommon coins over 2 days (the rarest traded by 8 wallets)"
    }
  ],
  "ownership_map": [],
  "role": "holder",
  "role_words": "bought in graduates' first minutes and mostly didn't sell within them",
  "roles": [],
  "run": {
    "built_at": "2026-12-20T12:00:00Z",
    "coins": 30,
    "from": "2026-12-06T12:00:00Z",
    "id": 1,
    "method": "ownership/2.1",
    "to": "2026-12-20T12:00:00Z",
    "wallets": 30
  },
  "short": "7ktZ…iKFh",
  "sources": [
    "solana"
  ],
  "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
  "words": {
    "headline": "7ktZ…iKFh traded 10 graduates in their first minutes (60 days read): 10 buys, 0 sells; bought in graduates' first minutes and mostly didn't sell within them; in 1 group.",
    "notes": [
      "Moving together is coordination, not ownership: wallets that act at the same moments may be run by different people using the same tools or reacting to the same signal. One owner is said only when a paper trail (funding, transfers, transactions signed together, a lookup table one controls) backs it."
    ]
  }
} as const

/** B's page: funded by A (a paper trail) and their ownership group. */
export const walletPaperTrail = {
  "activity": {
    "buys": 1,
    "coins": 1,
    "days": 60,
    "first_at": "2026-12-19T08:10:00Z",
    "last_at": "2026-12-19T08:10:00Z",
    "paid_by_others": 0,
    "paid_for_others": 0,
    "recent": [
      {
        "buys": 1,
        "created": false,
        "first_buy_offset_slots": 1500,
        "first_sell_offset_slots": null,
        "graduated_at": "2026-12-19T08:00:00Z",
        "mint": "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
        "sells": 0,
        "sol_in": 0.1,
        "sol_out": 0.0,
        "symbol": "C3"
      }
    ],
    "sells": 0,
    "sol_in": 0.1,
    "sol_out": 0.0
  },
  "behaviour": {
    "public": false,
    "shown": false,
    "unvalidated": false,
    "words": "Behavioural findings (wallets moving together) are being validated and aren't shown yet: they appear only once a published validation shows they are right at least 90% of the time with two independent kinds of evidence. Until then this page shows coverage, roles, trading facts and paper-trail links only."
  },
  "coverage": {
    "words": "From graduates' early windows the brain read in the last 60 days (each pool's first minutes and each bonding curve's last minutes); trading outside them isn't seen."
  },
  "format": "ownership/2",
  "groups": [
    {
      "capped": false,
      "claim": "likely one operator: a paper trail joins them",
      "coins": [],
      "coins_count": 0,
      "core": [
        "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
        "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw"
      ],
      "error_rate": {
        "funded": {
          "strong": {
            "value": null,
            "words": "not yet measured"
          }
        }
      },
      "families": [
        "funding"
      ],
      "id": "da59091e3e72a979",
      "internal": false,
      "kind": "ownership",
      "links": [
        {
          "a": "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
          "about": "one wallet sent the other its first SOL",
          "alternative": "anyone can send a wallet its first SOL: a friend, a payment, a giveaway",
          "b": "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw",
          "base_rate": 1,
          "channel": "ownership",
          "claim": "a paper trail between them",
          "coins": [],
          "coins_count": 0,
          "error_rate": {
            "value": null,
            "words": "not yet measured"
          },
          "evidence": [
            "0909"
          ],
          "family": "funding",
          "found": null,
          "internal": false,
          "method": "funding",
          "path": null,
          "statistic": null,
          "strength": "strong",
          "tier": "paper_trail",
          "txs": [
            "fund-8AQLAv"
          ],
          "type": "funded",
          "via": null,
          "via_checked": null,
          "words": "86V3…SysE sent 8AQL…CKBw its first SOL"
        }
      ],
      "links_shown": 1,
      "members": [
        "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
        "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw"
      ],
      "robustness": 0.0,
      "robustness_words": "rests on one piece of evidence",
      "size": 2,
      "strength": "strong",
      "types": [
        "funded"
      ],
      "words": "2 wallets joined by a paper trail: funding (first SOL)"
    }
  ],
  "internal": false,
  "kind": "wallet",
  "links": [
    {
      "a": "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
      "about": "one wallet sent the other its first SOL",
      "alternative": "anyone can send a wallet its first SOL: a friend, a payment, a giveaway",
      "b": "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw",
      "base_rate": 1,
      "channel": "ownership",
      "claim": "a paper trail between them",
      "coins": [],
      "coins_count": 0,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "0909"
      ],
      "family": "funding",
      "found": null,
      "internal": false,
      "method": "funding",
      "path": null,
      "statistic": null,
      "strength": "strong",
      "tier": "paper_trail",
      "txs": [
        "fund-8AQLAv"
      ],
      "type": "funded",
      "via": null,
      "via_checked": null,
      "words": "86V3…SysE sent 8AQL…CKBw its first SOL"
    }
  ],
  "ownership_map": [],
  "role": "holder",
  "role_words": "bought in graduates' first minutes and mostly didn't sell within them",
  "roles": [],
  "run": {
    "built_at": "2026-12-20T12:00:00Z",
    "coins": 30,
    "from": "2026-12-06T12:00:00Z",
    "id": 1,
    "method": "ownership/2.1",
    "to": "2026-12-20T12:00:00Z",
    "wallets": 30
  },
  "short": "8AQL…CKBw",
  "sources": [
    "solana"
  ],
  "wallet": "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw",
  "words": {
    "headline": "8AQL…CKBw traded 1 graduates in their first minutes (60 days read): 1 buys, 0 sells; bought in graduates' first minutes and mostly didn't sell within them; in 1 group.",
    "notes": [
      "Behavioural findings (wallets moving together) are being validated and aren't shown yet: they appear only once a published validation shows they are right at least 90% of the time with two independent kinds of evidence. Until then this page shows coverage, roles, trading facts and paper-trail links only.",
      "Moving together is coordination, not ownership: wallets that act at the same moments may be run by different people using the same tools or reacting to the same signal. One owner is said only when a paper trail (funding, transfers, transactions signed together, a lookup table one controls) backs it."
    ]
  }
} as const

/** Coin C3 as a visitor sees it: read, its roles, A and B's paper-trail group. */
export const coinVisitor = {
  "behaviour": {
    "public": false,
    "shown": false,
    "unvalidated": false,
    "words": "Behavioural findings (wallets moving together) are being validated and aren't shown yet: they appear only once a published validation shows they are right at least 90% of the time with two independent kinds of evidence. Until then this page shows coverage, roles, trading facts and paper-trail links only."
  },
  "buyers": [
    {
      "buys": 1,
      "creator": false,
      "first_s": 124.4,
      "groups": [],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "7ktZ…iKFh",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 124.4,
      "groups": [],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "7por…TeaQ",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 0.0,
      "groups": [],
      "left_out": true,
      "role": "sniper",
      "roles": [
        "sniper",
        "every_launch"
      ],
      "sells": 0,
      "short": "7tj9…Cyu7",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "7tj9biW3KRJ7EEWmVUGigHiouCTXhV2dzcyvwma7Cyu7"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 320.0,
      "groups": [
        "da59091e3e72a979"
      ],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "86V3…SysE",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 600.0,
      "groups": [
        "da59091e3e72a979"
      ],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "8AQL…CKBw",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 58.8,
      "groups": [],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "Bswb…Hdvp",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "Bswb3UyeD1pUTaGiE6WvqwFpJZsQSEY1xhJePCDTHdvp"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 143.6,
      "groups": [],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "C9cm…GyDe",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "C9cmcgqgaD1P1wGjyHpc1SLsHCiD8VHJCKyGciPrGyDe"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 228.4,
      "groups": [],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "CRHx…GJWU",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "CRHxBthiwQCHaJGmiV8HAwRvFqZ1pk2aRxdtrEaFGJWU"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 313.2,
      "groups": [],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "Cgy8…FdoJ",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "Cgy8m6ZmJbPC8fGoTgRxLSWyEUPpWzmrfbJX5kkeFdoJ"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 398.0,
      "groups": [],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "CxeK…Ey68",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "CxeKLJRofna6h2GqCsjdVwc2D7EdDFX8uDy9KGw3Ey68"
    }
  ],
  "buyers_total": 10,
  "coverage": {
    "expired": false,
    "read": true,
    "windows": [
      {
        "from": "2026-12-19T08:00:00Z",
        "kind": "pool_first",
        "state": "done",
        "swaps": 10,
        "to": "2026-12-19T08:15:00Z"
      }
    ],
    "words": [
      "the pool's first minutes: read (10 swaps)"
    ]
  },
  "early_buying": {
    "roles": [
      {
        "early_buying_pct": 10.0,
        "role": "every_launch",
        "wallets": 1
      },
      {
        "early_buying_pct": 10.0,
        "role": "sniper",
        "wallets": 1
      }
    ],
    "sol": 1.0,
    "wallets": 10
  },
  "edges": [
    {
      "a": "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
      "about": "one wallet sent the other its first SOL",
      "alternative": "anyone can send a wallet its first SOL: a friend, a payment, a giveaway",
      "b": "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw",
      "base_rate": 1,
      "channel": "ownership",
      "claim": "a paper trail between them",
      "coins": [],
      "coins_count": 0,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "0909"
      ],
      "family": "funding",
      "found": null,
      "internal": false,
      "method": "funding",
      "path": null,
      "statistic": null,
      "strength": "strong",
      "tier": "paper_trail",
      "txs": [
        "fund-8AQLAv"
      ],
      "type": "funded",
      "via": null,
      "via_checked": null,
      "words": "86V3…SysE sent 8AQL…CKBw its first SOL"
    }
  ],
  "edges_cut": false,
  "format": "ownership/2",
  "graduated_at": "2026-12-19T08:00:00Z",
  "groups": {
    "coordination": [],
    "ownership": [
      {
        "capped": false,
        "claim": "likely one operator: a paper trail joins them",
        "coins": [],
        "coins_count": 0,
        "core": [
          "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
          "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw"
        ],
        "early_buying_pct": 20.0,
        "error_rate": {
          "funded": {
            "strong": {
              "value": null,
              "words": "not yet measured"
            }
          }
        },
        "families": [
          "funding"
        ],
        "id": "da59091e3e72a979",
        "internal": false,
        "kind": "ownership",
        "links": [
          {
            "a": "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
            "about": "one wallet sent the other its first SOL",
            "alternative": "anyone can send a wallet its first SOL: a friend, a payment, a giveaway",
            "b": "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw",
            "base_rate": 1,
            "channel": "ownership",
            "claim": "a paper trail between them",
            "coins": [],
            "coins_count": 0,
            "error_rate": {
              "value": null,
              "words": "not yet measured"
            },
            "evidence": [
              "0909"
            ],
            "family": "funding",
            "found": null,
            "internal": false,
            "method": "funding",
            "path": null,
            "statistic": null,
            "strength": "strong",
            "tier": "paper_trail",
            "txs": [
              "fund-8AQLAv"
            ],
            "type": "funded",
            "via": null,
            "via_checked": null,
            "words": "86V3…SysE sent 8AQL…CKBw its first SOL"
          }
        ],
        "links_shown": 1,
        "members": [
          "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
          "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw"
        ],
        "members_here": 2,
        "robustness": 0.0,
        "robustness_words": "rests on one piece of evidence",
        "size": 2,
        "strength": "strong",
        "types": [
          "funded"
        ],
        "words": "2 wallets joined by a paper trail: funding (first SOL)"
      }
    ]
  },
  "internal": false,
  "kind": "coin",
  "mint": "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
  "ownership_map": null,
  "pool": "4ahfaxgYLok1PoFu7qHhRPuRwR9fhNPTcdKn69Nkbf6U",
  "run": {
    "built_at": "2026-12-20T12:00:00Z",
    "coins": 30,
    "from": "2026-12-06T12:00:00Z",
    "id": 1,
    "method": "ownership/2.1",
    "to": "2026-12-20T12:00:00Z",
    "wallets": 30
  },
  "sources": [
    "solana"
  ],
  "symbol": "C3",
  "trades": [
    {
      "side": "buy",
      "sol": 0.1,
      "t": 0.0,
      "wallet": "7tj9biW3KRJ7EEWmVUGigHiouCTXhV2dzcyvwma7Cyu7"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 58.8,
      "wallet": "Bswb3UyeD1pUTaGiE6WvqwFpJZsQSEY1xhJePCDTHdvp"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 124.4,
      "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 124.4,
      "wallet": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 143.6,
      "wallet": "C9cmcgqgaD1P1wGjyHpc1SLsHCiD8VHJCKyGciPrGyDe"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 228.4,
      "wallet": "CRHxBthiwQCHaJGmiV8HAwRvFqZ1pk2aRxdtrEaFGJWU"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 313.2,
      "wallet": "Cgy8m6ZmJbPC8fGoTgRxLSWyEUPpWzmrfbJX5kkeFdoJ"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 320.0,
      "wallet": "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 398.0,
      "wallet": "CxeKLJRofna6h2GqCsjdVwc2D7EdDFX8uDy9KGw3Ey68"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 600.0,
      "wallet": "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw"
    }
  ],
  "trades_cut": false,
  "words": {
    "headline": "10 wallets bought in the windows read; 1 group joined by a paper trail among them.",
    "notes": [
      "Behavioural findings (wallets moving together) are being validated and aren't shown yet: they appear only once a published validation shows they are right at least 90% of the time with two independent kinds of evidence. Until then this page shows coverage, roles, trading facts and paper-trail links only.",
      "Moving together is coordination, not ownership: wallets that act at the same moments may be run by different people using the same tools or reacting to the same signal. One owner is said only when a paper trail (funding, transfers, transactions signed together, a lookup table one controls) backs it."
    ]
  }
} as const

/** Coin C0 with behaviour public: X and Y's group moving together. */
export const coinPublic = {
  "behaviour": {
    "public": true,
    "shown": true,
    "unvalidated": false,
    "words": null
  },
  "buyers": [
    {
      "buys": 1,
      "creator": false,
      "first_s": 80.0,
      "groups": [
        "e0bb88848ed34851"
      ],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "7ktZ…iKFh",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 80.0,
      "groups": [
        "e0bb88848ed34851"
      ],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "7por…TeaQ",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 0.0,
      "groups": [],
      "left_out": true,
      "role": "sniper",
      "roles": [
        "sniper",
        "every_launch"
      ],
      "sells": 0,
      "short": "7tj9…Cyu7",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "7tj9biW3KRJ7EEWmVUGigHiouCTXhV2dzcyvwma7Cyu7"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 360.0,
      "groups": [],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "82Zj…heYX",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "82ZjtKS4W1tZWR1nN4vZG3GLPWsw3cQH7SKF4XfJheYX"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 2.8,
      "groups": [],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "Bp2H…YJc7",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "Bp2HuBWdciXFKV2CnoC1Z4V44QfCmArCQHdzKpArYJc7"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 87.6,
      "groups": [],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "C5hU…Xdtw",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "C5hUUPNfyui9sr2EXzVgiZa733W1TRbUdvJcZLMFXdtw"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 172.4,
      "groups": [],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "CMNf…WyBm",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "CMNf3bEiM6u4SD2GHBoMt4fA1gLp9gLksYyEnrXeWyBm"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 257.2,
      "groups": [],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "Cd3q…WJUb",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "Cd3qco6kiJ5xza2J2P733ZkCzKBcqw637Bds2Ni3WJUb"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 342.0,
      "groups": [],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "Ctj2…VdmR",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "Ctj2Bzxo5VGsYw2KmaQiD4qFxx2RYBqKLpJVFttSVdmR"
    }
  ],
  "buyers_total": 9,
  "coverage": {
    "expired": false,
    "read": true,
    "windows": [
      {
        "from": "2026-12-19T05:00:00Z",
        "kind": "pool_first",
        "state": "done",
        "swaps": 9,
        "to": "2026-12-19T05:15:00Z"
      }
    ],
    "words": [
      "the pool's first minutes: read (9 swaps)"
    ]
  },
  "early_buying": {
    "roles": [
      {
        "early_buying_pct": 11.11,
        "role": "every_launch",
        "wallets": 1
      },
      {
        "early_buying_pct": 11.11,
        "role": "sniper",
        "wallets": 1
      }
    ],
    "sol": 0.9,
    "wallets": 9
  },
  "edges": [
    {
      "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
      "about": "both wallets entered the same coins within a few slots of each other, more often than chance allows",
      "alternative": "both may react to the same public signal (a launch, a listing, a post) with fast tools; timing shows coordination, never one owner",
      "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
        "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
        "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
        "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
        "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_count": 10,
      "error_rate": {
        "base_rate": null,
        "measured_at": "2026-12-22T14:14:35.220858Z",
        "n": 200,
        "precision": 0.95,
        "value": 0.050000000000000044,
        "words": "at most 5.0% wrong in validation (200 pairs, measured 2026-12-22)"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "timing",
      "found": null,
      "internal": false,
      "method": "co_trading",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 2,
        "expected": 1.5,
        "p": 5.918445352826328e-09,
        "q": 1.1836890705652656e-08,
        "same_slot": 10,
        "shared_coins": 10,
        "stratum": 1,
        "support": 10,
        "survives_any_coin": true
      },
      "strength": "strong",
      "tier": "behaviour",
      "txs": [
        "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
        "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
        "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
        "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
        "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
      ],
      "type": "co_entry",
      "via": null,
      "via_checked": null,
      "words": "7por…TeaQ and 7ktZ…iKFh entered 10 of the 10 coins both traded within 2 slots of each other (chance alone: about 1.5; 30 coins read)"
    },
    {
      "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
      "about": "one wallet traded the same coins within a lag of the other (seconds to minutes, not the same moment), in more coins than the coins' own crowds and the wallets' own timing allow",
      "alternative": "both may react, with different delays, to the same signals (a post, an alert, a price move) without acting together",
      "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
        "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
        "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
        "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
        "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_count": 10,
      "error_rate": {
        "base_rate": null,
        "measured_at": "2026-12-22T14:14:35.500061Z",
        "n": 200,
        "precision": 0.92,
        "value": 0.07999999999999996,
        "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "timing",
      "found": null,
      "internal": false,
      "method": "excitation",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 13,
        "expected": 1.03,
        "p": 5.120000000000003e-10,
        "q": 1.0240000000000006e-09,
        "same_slot": 10,
        "shared_coins": 10,
        "stratum": 1,
        "support": 10,
        "survives_any_coin": true
      },
      "strength": "moderate",
      "tier": "behaviour",
      "txs": [
        "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
        "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
        "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
        "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
        "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
      ],
      "type": "co_excite",
      "via": null,
      "via_checked": null,
      "words": "7por…TeaQ and 7ktZ…iKFh traded 10 of the 10 coins both traded within 5 s of each other (chance alone: about 1.0; 30 coins read)"
    },
    {
      "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
      "about": "both wallets played the same coins the same uncommon way (entry timing, size, buys, exit timing, gain, share sold), more often than the coins' crowds and their own habits allow",
      "alternative": "the same trading app or strategy, set up the same way by different people",
      "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
        "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
        "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
        "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
        "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_count": 10,
      "error_rate": {
        "base_rate": null,
        "measured_at": "2026-12-22T14:14:35.444060Z",
        "n": 200,
        "precision": 0.92,
        "value": 0.07999999999999996,
        "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "playbook",
      "found": null,
      "internal": false,
      "method": "playbooks",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 0,
        "expected": 4.42,
        "p": 0.00028233890675201026,
        "q": 0.0005646778135040205,
        "same_slot": 0,
        "shared_coins": 10,
        "stratum": 1,
        "support": 10,
        "survives_any_coin": true
      },
      "strength": "moderate",
      "tier": "behaviour",
      "txs": [
        "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
        "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
        "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
        "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
        "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
      ],
      "type": "same_playbook",
      "via": null,
      "via_checked": null,
      "words": "7por…TeaQ and 7ktZ…iKFh played 10 of the same coins the same uncommon way"
    },
    {
      "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
      "about": "both wallets' trades were sent with the same uncommon settings (compute limit and price, tip, programs, how token accounts were opened)",
      "alternative": "wallets set up with the same trading software and the same custom settings",
      "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
      "base_rate": 2,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_count": 1,
      "error_rate": {
        "base_rate": null,
        "measured_at": "2026-12-22T14:14:35.388212Z",
        "n": 200,
        "precision": 0.93,
        "value": 0.06999999999999995,
        "words": "at most 7.0% wrong in validation (200 pairs, measured 2026-12-22)"
      },
      "evidence": [
        "cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd"
      ],
      "family": "settings",
      "found": null,
      "internal": false,
      "method": "fingerprints",
      "path": null,
      "statistic": null,
      "strength": "moderate",
      "tier": "behaviour",
      "txs": [
        "4fFhrWA3xL89NuPV9wNbvPNZjbHTWa58A3MRTLSTzq9q1XeVxFN9KGGNbyULwym9ZZuS77LbJaZ2wabJXPgckm8q",
        "5gY84bkYamey3eQ9JKyKPeTtS69L42d6CZq6nucCtctWnGLgKMmToKZYrStH6tzfeub3VDqyzQsgJMetTy3j2Ytj"
      ],
      "type": "same_settings",
      "via": null,
      "via_checked": null,
      "words": "7por…TeaQ and 7ktZ…iKFh sent trades with the same uncommon settings (2 wallets use it)"
    },
    {
      "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
      "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
      "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
      "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
        "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
        "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
        "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
        "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_count": 10,
      "error_rate": {
        "base_rate": null,
        "measured_at": "2026-12-22T14:14:35.425587Z",
        "n": 200,
        "precision": 0.92,
        "value": 0.07999999999999996,
        "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "overlap",
      "found": null,
      "internal": false,
      "method": "overlap",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 0,
        "expected": 1.8,
        "p": 0.006978003025527424,
        "q": 0.006978003025527424,
        "same_slot": 0,
        "shared_coins": 10,
        "stratum": 1,
        "support": 10,
        "survives_any_coin": false
      },
      "strength": "weak",
      "tier": "behaviour",
      "txs": [
        "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
        "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
        "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
        "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
        "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
      ],
      "type": "rare_overlap",
      "via": null,
      "via_checked": null,
      "words": "7por…TeaQ and 7ktZ…iKFh both traded 10 uncommon coins over 2 days (the rarest traded by 8 wallets)"
    }
  ],
  "edges_cut": false,
  "format": "ownership/2",
  "graduated_at": "2026-12-19T05:00:00Z",
  "groups": {
    "coordination": [
      {
        "capped": false,
        "claim": "coordination, not ownership",
        "coins": [
          "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
          "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
          "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
          "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
          "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
          "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
          "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
          "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
          "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
          "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
        ],
        "coins_count": 10,
        "core": [
          "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
          "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
        ],
        "early_buying_pct": 22.22,
        "error_rate": {
          "co_entry": {
            "strong": {
              "base_rate": null,
              "measured_at": "2026-12-22T14:14:35.220858Z",
              "n": 200,
              "precision": 0.95,
              "value": 0.050000000000000044,
              "words": "at most 5.0% wrong in validation (200 pairs, measured 2026-12-22)"
            }
          },
          "co_excite": {
            "moderate": {
              "base_rate": null,
              "measured_at": "2026-12-22T14:14:35.500061Z",
              "n": 200,
              "precision": 0.92,
              "value": 0.07999999999999996,
              "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
            }
          },
          "rare_overlap": {
            "weak": {
              "base_rate": null,
              "measured_at": "2026-12-22T14:14:35.425587Z",
              "n": 200,
              "precision": 0.92,
              "value": 0.07999999999999996,
              "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
            }
          },
          "same_playbook": {
            "moderate": {
              "base_rate": null,
              "measured_at": "2026-12-22T14:14:35.444060Z",
              "n": 200,
              "precision": 0.92,
              "value": 0.07999999999999996,
              "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
            }
          },
          "same_settings": {
            "moderate": {
              "base_rate": null,
              "measured_at": "2026-12-22T14:14:35.388212Z",
              "n": 200,
              "precision": 0.93,
              "value": 0.06999999999999995,
              "words": "at most 7.0% wrong in validation (200 pairs, measured 2026-12-22)"
            }
          }
        },
        "families": [
          "overlap",
          "playbook",
          "settings",
          "timing"
        ],
        "id": "e0bb88848ed34851",
        "internal": false,
        "kind": "coordination",
        "links": [
          {
            "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
            "about": "both wallets entered the same coins within a few slots of each other, more often than chance allows",
            "alternative": "both may react to the same public signal (a launch, a listing, a post) with fast tools; timing shows coordination, never one owner",
            "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
            "base_rate": null,
            "channel": "coordination",
            "claim": "coordination, not ownership",
            "coins": [
              "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
              "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
              "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
              "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
              "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
              "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
              "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
              "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
              "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
              "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
            ],
            "coins_count": 10,
            "error_rate": {
              "base_rate": null,
              "measured_at": "2026-12-22T14:14:35.220858Z",
              "n": 200,
              "precision": 0.95,
              "value": 0.050000000000000044,
              "words": "at most 5.0% wrong in validation (200 pairs, measured 2026-12-22)"
            },
            "evidence": [
              "abababababababababababababababababababababababababababababababab"
            ],
            "family": "timing",
            "found": null,
            "internal": false,
            "method": "co_trading",
            "path": null,
            "statistic": {
              "a_first": 0,
              "b_first": 0,
              "delta_slots": 2,
              "expected": 1.5,
              "p": 5.918445352826328e-09,
              "q": 1.1836890705652656e-08,
              "same_slot": 10,
              "shared_coins": 10,
              "stratum": 1,
              "support": 10,
              "survives_any_coin": true
            },
            "strength": "strong",
            "tier": "behaviour",
            "txs": [
              "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
              "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
              "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
              "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
              "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
            ],
            "type": "co_entry",
            "via": null,
            "via_checked": null,
            "words": "7por…TeaQ and 7ktZ…iKFh entered 10 of the 10 coins both traded within 2 slots of each other (chance alone: about 1.5; 30 coins read)"
          },
          {
            "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
            "about": "one wallet traded the same coins within a lag of the other (seconds to minutes, not the same moment), in more coins than the coins' own crowds and the wallets' own timing allow",
            "alternative": "both may react, with different delays, to the same signals (a post, an alert, a price move) without acting together",
            "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
            "base_rate": null,
            "channel": "coordination",
            "claim": "coordination, not ownership",
            "coins": [
              "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
              "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
              "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
              "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
              "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
              "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
              "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
              "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
              "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
              "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
            ],
            "coins_count": 10,
            "error_rate": {
              "base_rate": null,
              "measured_at": "2026-12-22T14:14:35.500061Z",
              "n": 200,
              "precision": 0.92,
              "value": 0.07999999999999996,
              "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
            },
            "evidence": [
              "abababababababababababababababababababababababababababababababab"
            ],
            "family": "timing",
            "found": null,
            "internal": false,
            "method": "excitation",
            "path": null,
            "statistic": {
              "a_first": 0,
              "b_first": 0,
              "delta_slots": 13,
              "expected": 1.03,
              "p": 5.120000000000003e-10,
              "q": 1.0240000000000006e-09,
              "same_slot": 10,
              "shared_coins": 10,
              "stratum": 1,
              "support": 10,
              "survives_any_coin": true
            },
            "strength": "moderate",
            "tier": "behaviour",
            "txs": [
              "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
              "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
              "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
              "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
              "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
            ],
            "type": "co_excite",
            "via": null,
            "via_checked": null,
            "words": "7por…TeaQ and 7ktZ…iKFh traded 10 of the 10 coins both traded within 5 s of each other (chance alone: about 1.0; 30 coins read)"
          },
          {
            "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
            "about": "both wallets played the same coins the same uncommon way (entry timing, size, buys, exit timing, gain, share sold), more often than the coins' crowds and their own habits allow",
            "alternative": "the same trading app or strategy, set up the same way by different people",
            "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
            "base_rate": null,
            "channel": "coordination",
            "claim": "coordination, not ownership",
            "coins": [
              "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
              "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
              "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
              "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
              "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
              "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
              "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
              "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
              "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
              "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
            ],
            "coins_count": 10,
            "error_rate": {
              "base_rate": null,
              "measured_at": "2026-12-22T14:14:35.444060Z",
              "n": 200,
              "precision": 0.92,
              "value": 0.07999999999999996,
              "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
            },
            "evidence": [
              "abababababababababababababababababababababababababababababababab"
            ],
            "family": "playbook",
            "found": null,
            "internal": false,
            "method": "playbooks",
            "path": null,
            "statistic": {
              "a_first": 0,
              "b_first": 0,
              "delta_slots": 0,
              "expected": 4.42,
              "p": 0.00028233890675201026,
              "q": 0.0005646778135040205,
              "same_slot": 0,
              "shared_coins": 10,
              "stratum": 1,
              "support": 10,
              "survives_any_coin": true
            },
            "strength": "moderate",
            "tier": "behaviour",
            "txs": [
              "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
              "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
              "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
              "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
              "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
            ],
            "type": "same_playbook",
            "via": null,
            "via_checked": null,
            "words": "7por…TeaQ and 7ktZ…iKFh played 10 of the same coins the same uncommon way"
          },
          {
            "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
            "about": "both wallets' trades were sent with the same uncommon settings (compute limit and price, tip, programs, how token accounts were opened)",
            "alternative": "wallets set up with the same trading software and the same custom settings",
            "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
            "base_rate": 2,
            "channel": "coordination",
            "claim": "coordination, not ownership",
            "coins": [
              "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
            ],
            "coins_count": 1,
            "error_rate": {
              "base_rate": null,
              "measured_at": "2026-12-22T14:14:35.388212Z",
              "n": 200,
              "precision": 0.93,
              "value": 0.06999999999999995,
              "words": "at most 7.0% wrong in validation (200 pairs, measured 2026-12-22)"
            },
            "evidence": [
              "cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd"
            ],
            "family": "settings",
            "found": null,
            "internal": false,
            "method": "fingerprints",
            "path": null,
            "statistic": null,
            "strength": "moderate",
            "tier": "behaviour",
            "txs": [
              "4fFhrWA3xL89NuPV9wNbvPNZjbHTWa58A3MRTLSTzq9q1XeVxFN9KGGNbyULwym9ZZuS77LbJaZ2wabJXPgckm8q",
              "5gY84bkYamey3eQ9JKyKPeTtS69L42d6CZq6nucCtctWnGLgKMmToKZYrStH6tzfeub3VDqyzQsgJMetTy3j2Ytj"
            ],
            "type": "same_settings",
            "via": null,
            "via_checked": null,
            "words": "7por…TeaQ and 7ktZ…iKFh sent trades with the same uncommon settings (2 wallets use it)"
          },
          {
            "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
            "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
            "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
            "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
            "base_rate": null,
            "channel": "coordination",
            "claim": "coordination, not ownership",
            "coins": [
              "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
              "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
              "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
              "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
              "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
              "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
              "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
              "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
              "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
              "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
            ],
            "coins_count": 10,
            "error_rate": {
              "base_rate": null,
              "measured_at": "2026-12-22T14:14:35.425587Z",
              "n": 200,
              "precision": 0.92,
              "value": 0.07999999999999996,
              "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
            },
            "evidence": [
              "abababababababababababababababababababababababababababababababab"
            ],
            "family": "overlap",
            "found": null,
            "internal": false,
            "method": "overlap",
            "path": null,
            "statistic": {
              "a_first": 0,
              "b_first": 0,
              "delta_slots": 0,
              "expected": 1.8,
              "p": 0.006978003025527424,
              "q": 0.006978003025527424,
              "same_slot": 0,
              "shared_coins": 10,
              "stratum": 1,
              "support": 10,
              "survives_any_coin": false
            },
            "strength": "weak",
            "tier": "behaviour",
            "txs": [
              "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
              "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
              "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
              "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
              "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
            ],
            "type": "rare_overlap",
            "via": null,
            "via_checked": null,
            "words": "7por…TeaQ and 7ktZ…iKFh both traded 10 uncommon coins over 2 days (the rarest traded by 8 wallets)"
          }
        ],
        "links_shown": 5,
        "members": [
          "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
          "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
        ],
        "members_here": 2,
        "robustness": 1.0,
        "robustness_words": "holds with any one piece of its evidence left out",
        "size": 2,
        "strength": "strong",
        "types": [
          "co_entry",
          "co_excite",
          "rare_overlap",
          "same_playbook",
          "same_settings"
        ],
        "words": "2 wallets moving together: trading the same uncommon coins, playing coins the same way, the same uncommon trade settings and entering or selling the same coins within moments, across 10 coins (coordination, not ownership)"
      }
    ],
    "ownership": []
  },
  "internal": false,
  "kind": "coin",
  "mint": "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5",
  "ownership_map": null,
  "pool": "4NwnA4HWZurKyXWNowJwYmb9CwX4gBKzwQKov1ExMf8M",
  "run": {
    "built_at": "2026-12-20T12:00:00Z",
    "coins": 30,
    "from": "2026-12-06T12:00:00Z",
    "id": 1,
    "method": "ownership/2.1",
    "to": "2026-12-20T12:00:00Z",
    "wallets": 30
  },
  "sources": [
    "solana"
  ],
  "symbol": "C0",
  "trades": [
    {
      "side": "buy",
      "sol": 0.1,
      "t": 0.0,
      "wallet": "7tj9biW3KRJ7EEWmVUGigHiouCTXhV2dzcyvwma7Cyu7"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 2.8,
      "wallet": "Bp2HuBWdciXFKV2CnoC1Z4V44QfCmArCQHdzKpArYJc7"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 80.0,
      "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 80.0,
      "wallet": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 87.6,
      "wallet": "C5hUUPNfyui9sr2EXzVgiZa733W1TRbUdvJcZLMFXdtw"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 172.4,
      "wallet": "CMNf3bEiM6u4SD2GHBoMt4fA1gLp9gLksYyEnrXeWyBm"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 257.2,
      "wallet": "Cd3qco6kiJ5xza2J2P733ZkCzKBcqw637Bds2Ni3WJUb"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 342.0,
      "wallet": "Ctj2Bzxo5VGsYw2KmaQiD4qFxx2RYBqKLpJVFttSVdmR"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 360.0,
      "wallet": "82ZjtKS4W1tZWR1nN4vZG3GLPWsw3cQH7SKF4XfJheYX"
    }
  ],
  "trades_cut": false,
  "words": {
    "headline": "9 wallets bought in the windows read; 0 groups joined by a paper trail among them; 1 moving together (coordination, not ownership).",
    "notes": [
      "Moving together is coordination, not ownership: wallets that act at the same moments may be run by different people using the same tools or reacting to the same signal. One owner is said only when a paper trail (funding, transfers, transactions signed together, a lookup table one controls) backs it."
    ]
  }
} as const

/** A coin whose only window was never read (missing, not quiet). */
export const coinMissing = {
  "behaviour": {
    "public": false,
    "shown": false,
    "unvalidated": false,
    "words": "Behavioural findings (wallets moving together) are being validated and aren't shown yet: they appear only once a published validation shows they are right at least 90% of the time with two independent kinds of evidence. Until then this page shows coverage, roles, trading facts and paper-trail links only."
  },
  "buyers": [],
  "buyers_total": null,
  "coverage": {
    "expired": false,
    "read": false,
    "windows": [
      {
        "from": "2026-12-20T11:00:00Z",
        "kind": "pool_first",
        "state": "skipped",
        "swaps": 0,
        "to": "2026-12-20T11:15:00Z"
      }
    ],
    "words": [
      "the pool's first minutes: never read (the day's credits ran out); missing, not quiet"
    ]
  },
  "early_buying": {
    "roles": [],
    "sol": null,
    "wallets": null,
    "words": "missing: not read"
  },
  "edges": [],
  "edges_cut": false,
  "format": "ownership/2",
  "graduated_at": "2026-12-20T11:00:00Z",
  "groups": {
    "coordination": [],
    "ownership": []
  },
  "internal": false,
  "kind": "coin",
  "mint": "3hkpj3dQevt4ad1JSx3ke1sWmMR3wYToMKfFLCnxtKuH",
  "ownership_map": null,
  "pool": "6QWeT6FpJrm8AF1btu6WH2k2Xhq6t5vbheKVfQavmeoZ",
  "run": {
    "built_at": "2026-12-20T12:00:00Z",
    "coins": 30,
    "from": "2026-12-06T12:00:00Z",
    "id": 1,
    "method": "ownership/2.1",
    "to": "2026-12-20T12:00:00Z",
    "wallets": 30
  },
  "sources": [
    "solana"
  ],
  "symbol": "C30",
  "trades": [],
  "trades_cut": false,
  "words": {
    "headline": "None of this coin's early windows has been read yet: its early trading is missing, not quiet.",
    "notes": [
      "Behavioural findings (wallets moving together) are being validated and aren't shown yet: they appear only once a published validation shows they are right at least 90% of the time with two independent kinds of evidence. Until then this page shows coverage, roles, trading facts and paper-trail links only.",
      "Moving together is coordination, not ownership: wallets that act at the same moments may be run by different people using the same tools or reacting to the same signal. One owner is said only when a paper trail (funding, transfers, transactions signed together, a lookup table one controls) backs it."
    ]
  }
} as const

/** The methods and the latest run, as a visitor sees them. */
export const methodsVisitor = {
  "behaviour": {
    "bar": "Behavioural links show publicly only with two independent kinds of evidence and at least 90% precision on the masked-funding test (wallets whose funding links are hidden: does behaviour alone find them?).",
    "public": false,
    "shown": false,
    "unvalidated": false,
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
      "checked": "On synthetic tapes with crowds that pile into price moves, bots with steady reaction times and copy-traders, it finds (almost) nothing; operators trading minutes apart are found. Its error rate on real wallets needs the masked-funding validation (not yet measured).",
      "does": "Counts the coins in which one wallet traded within a lag of the other (5 s to 5 min, entries near entries and exits near exits), against what chance gives when one wallet's moment is replaced by a random moment of the coin's own crowd (so bursts where many wallets pile in count for little) or by its own usual timing; the best lag is kept with a correction for trying several, and a false-discovery-rate control. A steady, tight lead is reported as following (copy-trading), not moving together.",
      "error_rate": "not yet measured",
      "fails": "Wallets reacting with different delays to the same outside signal (a post or an alert the tape can't see); coins where only two wallets trade.",
      "measured_at": null,
      "method": "excitation",
      "title": "Moving together, minutes apart",
      "types": [
        "co_excite"
      ]
    },
    {
      "checked": "On synthetic tapes where wallets pick coins by popularity in bursts of activity, it finds (almost) nothing; planted pairs sharing uncommon coins are found.",
      "does": "Weighs the coins two wallets both traded by how few wallets traded them (Adamic-Adar) and compares the total with what the two would share if one of them had picked as many coins, by popularity, among those that graduated while it was active; the shared coins must span two days or more.",
      "error_rate": "not yet measured",
      "fails": "Shared interests: one narrative, one caller channel or one launchpad followed by several people.",
      "measured_at": null,
      "method": "overlap",
      "title": "The same uncommon coins",
      "types": [
        "rare_overlap"
      ]
    },
    {
      "checked": "Base rates are counted on every run; on synthetic tapes with template bots and crowds it finds (almost) nothing.",
      "does": "Sums up each wallet's play in each coin (how soon it entered, how much SOL, how many buys, how soon it first sold, at what gain, how much it sold) and counts the coins in which two wallets played the same way, against the coin's crowd and each wallet's own habits. Playbooks that many wallets repeat are trading apps' or bots' defaults: software, never evidence.",
      "error_rate": "not yet measured",
      "fails": "Two people using the same app with the same custom settings.",
      "measured_at": null,
      "method": "playbooks",
      "title": "The same way of playing a coin",
      "types": [
        "same_playbook"
      ]
    },
    {
      "checked": "On synthetic crowds it finds (almost) nothing; planted operators are found.",
      "does": "Exits at the same price level at different moments (against the coin's crowd and each wallet's take-profit habits); buys within minutes that split one amount (equal parts, or parts adding up to a round amount; amounts many wallets use don't count); and, for pairs other evidence names, wallets starting or stopping within hours of each other (never from funding or wallet creation).",
      "error_rate": "not yet measured",
      "fails": "App take-profit defaults, round price levels, buy-size habits, market-wide events.",
      "measured_at": null,
      "method": "lifecycle",
      "title": "Same price levels, split buys, same lifetimes",
      "types": [
        "exit_level",
        "split_buy",
        "same_lifecycle"
      ]
    },
    {
      "checked": "The base rate is the population's own, measured on every run.",
      "does": "From trade histories read for candidate wallets: their active hours, the gaps between their trades and the long pauses they share, compared with every other pair of wallets read (asked only of pairs other evidence names).",
      "error_rate": "not yet measured",
      "fails": "Time zones and routines are shared by many people; bots never pause.",
      "measured_at": null,
      "method": "rhythm",
      "title": "Operator rhythm",
      "types": [
        "same_rhythm"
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
    },
    {
      "checked": "Signatures are checked against the transaction's own required signers; a transaction with more trading wallets than signatures (a program acting for one of them) links nobody; a consolidation needs each transfer decoded by the brain from the transaction itself.",
      "does": "The strongest tier, ranked above every other link: transactions in which several wallets each traded (every one of them had to sign), the signers of transfers the brain read again, and a coin sent by several wallets to one that then sold it.",
      "error_rate": "not yet measured",
      "fails": "Custodial bots and tools holding several people's keys; desks selling for clients.",
      "measured_at": null,
      "method": "co_signed",
      "title": "Signed together, and consolidated then sold",
      "types": [
        "co_signed",
        "consolidated"
      ]
    },
    {
      "checked": "Helius's transfer lists are only searched: every transfer a link shows is read again from its transaction and decoded by the brain before the link counts.",
      "does": "For candidates only (wallets in behavioural or fingerprint links, the strongest first), follows each wallet's first SOL back a few hops and the SOL it sent on one hop, stopping at exchanges (a labelled registry), services (the relayer rule) and wallets that funded or were paid by many. Two wallets whose funding meets (or one of whose first SOL traces back to the other), or who sent SOL to the same private wallet, are linked, with every transfer on the way.",
      "error_rate": "not yet measured",
      "fails": "A common source a few hops back can be a payment app or desk the registry doesn't know; only the newest 100 transfers of a receiver are read.",
      "measured_at": null,
      "method": "money_paths",
      "title": "Money paths (a few hops)",
      "types": [
        "funded_via",
        "funded_back",
        "common_sweep"
      ]
    },
    {
      "checked": "The per-exchange check samples deposits sweeping into the exchange's labelled hot wallets (at least five deposit addresses, none told apart by memo, the median paid by three wallets or fewer); every answer is kept.",
      "does": "An address that forwards what it receives, in full and within a day, to one exchange's wallets is that exchange's deposit address (Victor 2020's test). Two wallets paying into one are linked only for an exchange listed by the owner whose check shows its Solana deposit addresses are per customer; shared or memo-told deposits never link.",
      "error_rate": "not yet measured",
      "fails": "A customer's address paid by others, and addresses made to look like deposits (forwarding to an exchange) to join someone else's wallets; capped at five payers.",
      "measured_at": null,
      "method": "exchange_deposits",
      "title": "Exchange deposit addresses",
      "types": [
        "same_deposit"
      ]
    }
  ],
  "name": "Wallet Forensics",
  "sources": [
    "solana"
  ],
  "summary": {
    "checks": {
      "left": 37,
      "services_found": 1,
      "stopped": null,
      "tables_read": 1,
      "wallets_checked": 2
    },
    "classes": {
      "every_launch": 1,
      "service": 1,
      "sniper": 1
    },
    "coins": 30,
    "collapse_alarm": false,
    "hubs": {
      "service": 1
    },
    "missing_windows": 1,
    "ownership_groups": 3,
    "run": {
      "built_at": "2026-12-20T12:00:00Z",
      "coins": 30,
      "from": "2026-12-06T12:00:00Z",
      "id": 1,
      "method": "ownership/2.1",
      "to": "2026-12-20T12:00:00Z",
      "wallets": 30
    },
    "software_settings": 0,
    "wallets": 30
  },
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
    },
    {
      "about": "one wallet traded the same coins within a lag of the other (seconds to minutes, not the same moment), in more coins than the coins' own crowds and the wallets' own timing allow",
      "alternative": "both may react, with different delays, to the same signals (a post, an alert, a price move) without acting together",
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
      "family": "timing",
      "method": "excitation",
      "strength": "moderate at q ≤ 0.001 with 8 coins or more that survives leaving any coin out, else weak; never strong on its own",
      "strengths": [
        "moderate",
        "weak"
      ],
      "type": "co_excite"
    },
    {
      "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
      "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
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
      "family": "overlap",
      "method": "overlap",
      "strength": "moderate at q ≤ 0.001 with 8 coins or more that survives leaving any day out, else weak",
      "strengths": [
        "moderate",
        "weak"
      ],
      "type": "rare_overlap"
    },
    {
      "about": "both wallets played the same coins the same uncommon way (entry timing, size, buys, exit timing, gain, share sold), more often than the coins' crowds and their own habits allow",
      "alternative": "the same trading app or strategy, set up the same way by different people",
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
      "family": "playbook",
      "method": "playbooks",
      "strength": "moderate at q ≤ 0.001 with 8 coins or more that survives leaving any coin out, else weak; playbooks many wallets repeat are software and count nothing",
      "strengths": [
        "moderate",
        "weak"
      ],
      "type": "same_playbook"
    },
    {
      "about": "both wallets first sold the same coins at the same price level (within 2%) but at different moments",
      "alternative": "the same take-profit or stop-loss setting in a trading app, or round price levels many traders watch",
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
      "family": "price",
      "method": "lifecycle",
      "strength": "moderate at q ≤ 0.001 with 8 coins or more that survives leaving any coin out, else weak",
      "strengths": [
        "moderate",
        "weak"
      ],
      "type": "exit_level"
    },
    {
      "about": "both wallets bought the same coins within minutes with amounts that split one amount (equal parts, or parts that add up to a round amount)",
      "alternative": "people who size trades the same way, or a tool that splits buys for its users",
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
      "family": "holdings",
      "method": "lifecycle",
      "strength": "moderate at q ≤ 0.001 with 8 coins or more that survives leaving any coin out, else weak; amounts many wallets use count nothing",
      "strengths": [
        "moderate",
        "weak"
      ],
      "type": "split_buy"
    },
    {
      "about": "both wallets started or stopped trading within hours of each other, rarer than among all wallets read (asked only of pairs other evidence names)",
      "alternative": "a market event (a new launchpad, a crash) starts and stops many wallets at once",
      "channel": "coordination",
      "error_rate": {
        "weak": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "lifecycle",
      "method": "lifecycle",
      "strength": "weak",
      "strengths": [
        "weak"
      ],
      "type": "same_lifecycle"
    },
    {
      "about": "both wallets trade in the same hours, with the same gaps and the same pauses, more alike than pairs of all wallets read (asked only of pairs other evidence names)",
      "alternative": "people in one time zone keep the same hours; bots never pause",
      "channel": "coordination",
      "error_rate": {
        "weak": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "rhythm",
      "method": "rhythm",
      "strength": "weak",
      "strengths": [
        "weak"
      ],
      "type": "same_rhythm"
    },
    {
      "about": "both wallets signed one transaction: each traded in it, or both signed a transfer the brain decoded",
      "alternative": "a tool or custodial bot holding several people's keys can sign for all of them in one transaction",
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
      "method": "co_signed",
      "strength": "strong; moderate when either wallet signed transactions with more than three others; none when a wallet signed with many",
      "strengths": [
        "strong",
        "moderate"
      ],
      "type": "co_signed"
    },
    {
      "about": "one wallet sent the coin to another, which then sold it, and at least one other wallet did the same into the same seller",
      "alternative": "a desk or a market maker can collect tokens from clients and sell them on their behalf",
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
      "family": "consolidated",
      "method": "co_signed",
      "strength": "strong when the seller got the coin from three wallets or fewer, else moderate; none from many",
      "strengths": [
        "strong",
        "moderate"
      ],
      "type": "consolidated"
    },
    {
      "about": "both wallets' first SOL traces back to the same wallet through a few private wallets (every transfer on the path shown)",
      "alternative": "money changes hands: a common source a few transfers back can be a payment app, an OTC desk or a faucet the registry doesn't know",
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
      "family": "funding",
      "method": "money_paths",
      "strength": "moderate when each side is at most two transfers long and every wallet the money passed through funded three wallets or fewer; weak otherwise; never through an exchange, a service or a wallet that funded many",
      "strengths": [
        "moderate",
        "weak"
      ],
      "type": "funded_via"
    },
    {
      "about": "one wallet's SOL reached the other's first SOL a few transfers back, through private wallets (every transfer on the path shown)",
      "alternative": "money changes hands: a payment a few transfers back can have gone through people who don't know each other",
      "channel": "ownership",
      "error_rate": {
        "weak": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "funding",
      "method": "money_paths",
      "strength": "weak: at least three transfers on one side; never through an exchange, a service or a wallet that funded many",
      "strengths": [
        "weak"
      ],
      "type": "funded_back"
    },
    {
      "about": "both wallets sent SOL to the same wallet, read and found to be neither an exchange, a deposit address nor a service",
      "alternative": "a person or a group collecting payments from several people (a shared purchase, a pool) receives from each of them",
      "channel": "ownership",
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
      "family": "transfer",
      "method": "money_paths",
      "strength": "strong when that wallet was paid by three wallets or fewer, moderate up to five, weak below the hub threshold",
      "strengths": [
        "strong",
        "moderate",
        "weak"
      ],
      "type": "common_sweep"
    },
    {
      "about": "both wallets paid into the same exchange deposit address (one that forwards what it receives to one exchange), at an exchange checked to give each customer its own address",
      "alternative": "a customer's deposit address can be paid by others (a payment, a withdrawal from elsewhere), and an address made to look like one (forwarding to an exchange) links whoever pays it",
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
      "family": "deposit",
      "method": "exchange_deposits",
      "strength": "strong when the deposit address was paid by three wallets or fewer, moderate up to five; none past five",
      "strengths": [
        "strong",
        "moderate"
      ],
      "type": "same_deposit"
    }
  ],
  "validated": false,
  "validation": null,
  "words": {
    "headline": "Wallet Forensics reads every graduate's first minutes of trading and asks which wallets are joined by a paper trail and which only move together.",
    "notes": [
      "Moving together is coordination, not ownership: wallets that act at the same moments may be run by different people using the same tools or reacting to the same signal. One owner is said only when a paper trail (funding, transfers, transactions signed together, a lookup table one controls) backs it.",
      "Facts from Solana only: no identities, no judgement of why anyone traded, no rankings of wallets, no alerts that follow a wallet."
    ]
  }
} as const

/** The methods once behaviour is public and validated. */
export const methodsPublic = {
  "behaviour": {
    "bar": "Behavioural links show publicly only with two independent kinds of evidence and at least 90% precision on the masked-funding test (wallets whose funding links are hidden: does behaviour alone find them?).",
    "public": true,
    "shown": true,
    "unvalidated": false,
    "words": null
  },
  "format": "ownership/2",
  "kind": "methods",
  "methods": [
    {
      "checked": "On synthetic tapes with no planted structure the method finds (almost) nothing; on planted pairs it finds them. On real wallets its error rate comes from the validation report: wallets joined by a paper trail, with every funding-derived input hidden, on later graduates than any fitting, by activity.",
      "does": "Counts the coins two wallets entered (or sold) within a few slots of each other in graduates' early windows, against what chance gives when each wallet's timing is shuffled only inside a small window around its own moment (narrow near the launch, wider later), and keeps pairs whose excess survives a false-discovery-rate control.",
      "error_rate": "measured 2026-12-22 (see each type)",
      "fails": "Bots reacting to the same public signal, copy-traders (tested for: a steady lead is reported as following, not moving together), and launch-time crowds (left out).",
      "measured_at": "2026-12-22T14:14:35.220858Z",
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
      "measured_at": "2026-12-22T14:14:35.388212Z",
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
      "checked": "On synthetic tapes with crowds that pile into price moves, bots with steady reaction times and copy-traders, it finds (almost) nothing; operators trading minutes apart are found. Its error rate on real wallets needs the masked-funding validation (not yet measured).",
      "does": "Counts the coins in which one wallet traded within a lag of the other (5 s to 5 min, entries near entries and exits near exits), against what chance gives when one wallet's moment is replaced by a random moment of the coin's own crowd (so bursts where many wallets pile in count for little) or by its own usual timing; the best lag is kept with a correction for trying several, and a false-discovery-rate control. A steady, tight lead is reported as following (copy-trading), not moving together.",
      "error_rate": "measured 2026-12-22 (see each type)",
      "fails": "Wallets reacting with different delays to the same outside signal (a post or an alert the tape can't see); coins where only two wallets trade.",
      "measured_at": "2026-12-22T14:14:35.518827Z",
      "method": "excitation",
      "title": "Moving together, minutes apart",
      "types": [
        "co_excite"
      ]
    },
    {
      "checked": "On synthetic tapes where wallets pick coins by popularity in bursts of activity, it finds (almost) nothing; planted pairs sharing uncommon coins are found.",
      "does": "Weighs the coins two wallets both traded by how few wallets traded them (Adamic-Adar) and compares the total with what the two would share if one of them had picked as many coins, by popularity, among those that graduated while it was active; the shared coins must span two days or more.",
      "error_rate": "measured 2026-12-22 (see each type)",
      "fails": "Shared interests: one narrative, one caller channel or one launchpad followed by several people.",
      "measured_at": "2026-12-22T14:14:35.425587Z",
      "method": "overlap",
      "title": "The same uncommon coins",
      "types": [
        "rare_overlap"
      ]
    },
    {
      "checked": "Base rates are counted on every run; on synthetic tapes with template bots and crowds it finds (almost) nothing.",
      "does": "Sums up each wallet's play in each coin (how soon it entered, how much SOL, how many buys, how soon it first sold, at what gain, how much it sold) and counts the coins in which two wallets played the same way, against the coin's crowd and each wallet's own habits. Playbooks that many wallets repeat are trading apps' or bots' defaults: software, never evidence.",
      "error_rate": "measured 2026-12-22 (see each type)",
      "fails": "Two people using the same app with the same custom settings.",
      "measured_at": "2026-12-22T14:14:35.455449Z",
      "method": "playbooks",
      "title": "The same way of playing a coin",
      "types": [
        "same_playbook"
      ]
    },
    {
      "checked": "On synthetic crowds it finds (almost) nothing; planted operators are found.",
      "does": "Exits at the same price level at different moments (against the coin's crowd and each wallet's take-profit habits); buys within minutes that split one amount (equal parts, or parts adding up to a round amount; amounts many wallets use don't count); and, for pairs other evidence names, wallets starting or stopping within hours of each other (never from funding or wallet creation).",
      "error_rate": "measured 2026-12-22 (see each type)",
      "fails": "App take-profit defaults, round price levels, buy-size habits, market-wide events.",
      "measured_at": "2026-12-22T14:14:35.493430Z",
      "method": "lifecycle",
      "title": "Same price levels, split buys, same lifetimes",
      "types": [
        "exit_level",
        "split_buy",
        "same_lifecycle"
      ]
    },
    {
      "checked": "The base rate is the population's own, measured on every run.",
      "does": "From trade histories read for candidate wallets: their active hours, the gaps between their trades and the long pauses they share, compared with every other pair of wallets read (asked only of pairs other evidence names).",
      "error_rate": "not yet measured",
      "fails": "Time zones and routines are shared by many people; bots never pause.",
      "measured_at": null,
      "method": "rhythm",
      "title": "Operator rhythm",
      "types": [
        "same_rhythm"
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
    },
    {
      "checked": "Signatures are checked against the transaction's own required signers; a transaction with more trading wallets than signatures (a program acting for one of them) links nobody; a consolidation needs each transfer decoded by the brain from the transaction itself.",
      "does": "The strongest tier, ranked above every other link: transactions in which several wallets each traded (every one of them had to sign), the signers of transfers the brain read again, and a coin sent by several wallets to one that then sold it.",
      "error_rate": "not yet measured",
      "fails": "Custodial bots and tools holding several people's keys; desks selling for clients.",
      "measured_at": null,
      "method": "co_signed",
      "title": "Signed together, and consolidated then sold",
      "types": [
        "co_signed",
        "consolidated"
      ]
    },
    {
      "checked": "Helius's transfer lists are only searched: every transfer a link shows is read again from its transaction and decoded by the brain before the link counts.",
      "does": "For candidates only (wallets in behavioural or fingerprint links, the strongest first), follows each wallet's first SOL back a few hops and the SOL it sent on one hop, stopping at exchanges (a labelled registry), services (the relayer rule) and wallets that funded or were paid by many. Two wallets whose funding meets (or one of whose first SOL traces back to the other), or who sent SOL to the same private wallet, are linked, with every transfer on the way.",
      "error_rate": "not yet measured",
      "fails": "A common source a few hops back can be a payment app or desk the registry doesn't know; only the newest 100 transfers of a receiver are read.",
      "measured_at": null,
      "method": "money_paths",
      "title": "Money paths (a few hops)",
      "types": [
        "funded_via",
        "funded_back",
        "common_sweep"
      ]
    },
    {
      "checked": "The per-exchange check samples deposits sweeping into the exchange's labelled hot wallets (at least five deposit addresses, none told apart by memo, the median paid by three wallets or fewer); every answer is kept.",
      "does": "An address that forwards what it receives, in full and within a day, to one exchange's wallets is that exchange's deposit address (Victor 2020's test). Two wallets paying into one are linked only for an exchange listed by the owner whose check shows its Solana deposit addresses are per customer; shared or memo-told deposits never link.",
      "error_rate": "not yet measured",
      "fails": "A customer's address paid by others, and addresses made to look like deposits (forwarding to an exchange) to join someone else's wallets; capped at five payers.",
      "measured_at": null,
      "method": "exchange_deposits",
      "title": "Exchange deposit addresses",
      "types": [
        "same_deposit"
      ]
    }
  ],
  "name": "Wallet Forensics",
  "sources": [
    "solana"
  ],
  "summary": {
    "checks": {
      "left": 37,
      "services_found": 1,
      "stopped": null,
      "tables_read": 1,
      "wallets_checked": 2
    },
    "classes": {
      "every_launch": 1,
      "service": 1,
      "sniper": 1
    },
    "coins": 30,
    "collapse": {
      "coordination": {
        "alarm": false,
        "capped_groups": 0,
        "largest_component": 2,
        "linked": 2,
        "share": 1.0
      },
      "ownership": {
        "alarm": false,
        "capped_groups": 0,
        "largest_component": 2,
        "linked": 6,
        "share": 0.333
      }
    },
    "collapse_alarm": false,
    "coordination_groups": 1,
    "entries": {
      "crowded_events": 0,
      "crowded_intervals": 0,
      "cutoff_p": [
        0.0,
        0.025,
        0.0,
        0.0
      ],
      "hypotheses_bound": [
        91.0,
        2.0,
        1.0,
        1.0
      ],
      "significant": 1,
      "tested": 1
    },
    "exits": {
      "crowded_events": 0,
      "crowded_intervals": 0,
      "cutoff_p": [
        0.0,
        0.0,
        0.0,
        0.0
      ],
      "hypotheses_bound": [
        1.0,
        1.0,
        1.0,
        1.0
      ],
      "significant": 0,
      "tested": 0
    },
    "hubs": {
      "service": 1
    },
    "missing_windows": 1,
    "ownership_groups": 3,
    "placebo": {
      "entries_significant": 0,
      "entries_tested": 0,
      "exits_significant": 0,
      "exits_tested": 0,
      "seed": "6f776e6519662629",
      "words": "The same tape with every entry and exit redrawn inside its own jitter interval (a sample of the null itself): the tests should find about none."
    },
    "run": {
      "built_at": "2026-12-20T12:00:00Z",
      "coins": 30,
      "from": "2026-12-06T12:00:00Z",
      "id": 1,
      "method": "ownership/2.1",
      "to": "2026-12-20T12:00:00Z",
      "wallets": 30
    },
    "software_settings": 0,
    "wallets": 30
  },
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
          "base_rate": null,
          "measured_at": "2026-12-22T14:14:35.220858Z",
          "n": 200,
          "precision": 0.95,
          "value": 0.050000000000000044,
          "words": "at most 5.0% wrong in validation (200 pairs, measured 2026-12-22)"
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
          "base_rate": null,
          "measured_at": "2026-12-22T14:14:35.388212Z",
          "n": 200,
          "precision": 0.93,
          "value": 0.06999999999999995,
          "words": "at most 7.0% wrong in validation (200 pairs, measured 2026-12-22)"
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
    },
    {
      "about": "one wallet traded the same coins within a lag of the other (seconds to minutes, not the same moment), in more coins than the coins' own crowds and the wallets' own timing allow",
      "alternative": "both may react, with different delays, to the same signals (a post, an alert, a price move) without acting together",
      "channel": "coordination",
      "error_rate": {
        "moderate": {
          "base_rate": null,
          "measured_at": "2026-12-22T14:14:35.500061Z",
          "n": 200,
          "precision": 0.92,
          "value": 0.07999999999999996,
          "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
        },
        "weak": {
          "base_rate": null,
          "measured_at": "2026-12-22T14:14:35.518827Z",
          "n": 200,
          "precision": 0.92,
          "value": 0.07999999999999996,
          "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
        }
      },
      "family": "timing",
      "method": "excitation",
      "strength": "moderate at q ≤ 0.001 with 8 coins or more that survives leaving any coin out, else weak; never strong on its own",
      "strengths": [
        "moderate",
        "weak"
      ],
      "type": "co_excite"
    },
    {
      "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
      "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
      "channel": "coordination",
      "error_rate": {
        "moderate": {
          "base_rate": null,
          "measured_at": "2026-12-22T14:14:35.410848Z",
          "n": 200,
          "precision": 0.92,
          "value": 0.07999999999999996,
          "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
        },
        "weak": {
          "base_rate": null,
          "measured_at": "2026-12-22T14:14:35.425587Z",
          "n": 200,
          "precision": 0.92,
          "value": 0.07999999999999996,
          "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
        }
      },
      "family": "overlap",
      "method": "overlap",
      "strength": "moderate at q ≤ 0.001 with 8 coins or more that survives leaving any day out, else weak",
      "strengths": [
        "moderate",
        "weak"
      ],
      "type": "rare_overlap"
    },
    {
      "about": "both wallets played the same coins the same uncommon way (entry timing, size, buys, exit timing, gain, share sold), more often than the coins' crowds and their own habits allow",
      "alternative": "the same trading app or strategy, set up the same way by different people",
      "channel": "coordination",
      "error_rate": {
        "moderate": {
          "base_rate": null,
          "measured_at": "2026-12-22T14:14:35.444060Z",
          "n": 200,
          "precision": 0.92,
          "value": 0.07999999999999996,
          "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
        },
        "weak": {
          "base_rate": null,
          "measured_at": "2026-12-22T14:14:35.455449Z",
          "n": 200,
          "precision": 0.92,
          "value": 0.07999999999999996,
          "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
        }
      },
      "family": "playbook",
      "method": "playbooks",
      "strength": "moderate at q ≤ 0.001 with 8 coins or more that survives leaving any coin out, else weak; playbooks many wallets repeat are software and count nothing",
      "strengths": [
        "moderate",
        "weak"
      ],
      "type": "same_playbook"
    },
    {
      "about": "both wallets first sold the same coins at the same price level (within 2%) but at different moments",
      "alternative": "the same take-profit or stop-loss setting in a trading app, or round price levels many traders watch",
      "channel": "coordination",
      "error_rate": {
        "moderate": {
          "base_rate": null,
          "measured_at": "2026-12-22T14:14:35.487242Z",
          "n": 200,
          "precision": 0.92,
          "value": 0.07999999999999996,
          "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
        },
        "weak": {
          "base_rate": null,
          "measured_at": "2026-12-22T14:14:35.493430Z",
          "n": 200,
          "precision": 0.92,
          "value": 0.07999999999999996,
          "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
        }
      },
      "family": "price",
      "method": "lifecycle",
      "strength": "moderate at q ≤ 0.001 with 8 coins or more that survives leaving any coin out, else weak",
      "strengths": [
        "moderate",
        "weak"
      ],
      "type": "exit_level"
    },
    {
      "about": "both wallets bought the same coins within minutes with amounts that split one amount (equal parts, or parts that add up to a round amount)",
      "alternative": "people who size trades the same way, or a tool that splits buys for its users",
      "channel": "coordination",
      "error_rate": {
        "moderate": {
          "base_rate": null,
          "measured_at": "2026-12-22T14:14:35.467885Z",
          "n": 200,
          "precision": 0.92,
          "value": 0.07999999999999996,
          "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
        },
        "weak": {
          "base_rate": null,
          "measured_at": "2026-12-22T14:14:35.478975Z",
          "n": 200,
          "precision": 0.92,
          "value": 0.07999999999999996,
          "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
        }
      },
      "family": "holdings",
      "method": "lifecycle",
      "strength": "moderate at q ≤ 0.001 with 8 coins or more that survives leaving any coin out, else weak; amounts many wallets use count nothing",
      "strengths": [
        "moderate",
        "weak"
      ],
      "type": "split_buy"
    },
    {
      "about": "both wallets started or stopped trading within hours of each other, rarer than among all wallets read (asked only of pairs other evidence names)",
      "alternative": "a market event (a new launchpad, a crash) starts and stops many wallets at once",
      "channel": "coordination",
      "error_rate": {
        "weak": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "lifecycle",
      "method": "lifecycle",
      "strength": "weak",
      "strengths": [
        "weak"
      ],
      "type": "same_lifecycle"
    },
    {
      "about": "both wallets trade in the same hours, with the same gaps and the same pauses, more alike than pairs of all wallets read (asked only of pairs other evidence names)",
      "alternative": "people in one time zone keep the same hours; bots never pause",
      "channel": "coordination",
      "error_rate": {
        "weak": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "rhythm",
      "method": "rhythm",
      "strength": "weak",
      "strengths": [
        "weak"
      ],
      "type": "same_rhythm"
    },
    {
      "about": "both wallets signed one transaction: each traded in it, or both signed a transfer the brain decoded",
      "alternative": "a tool or custodial bot holding several people's keys can sign for all of them in one transaction",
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
      "method": "co_signed",
      "strength": "strong; moderate when either wallet signed transactions with more than three others; none when a wallet signed with many",
      "strengths": [
        "strong",
        "moderate"
      ],
      "type": "co_signed"
    },
    {
      "about": "one wallet sent the coin to another, which then sold it, and at least one other wallet did the same into the same seller",
      "alternative": "a desk or a market maker can collect tokens from clients and sell them on their behalf",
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
      "family": "consolidated",
      "method": "co_signed",
      "strength": "strong when the seller got the coin from three wallets or fewer, else moderate; none from many",
      "strengths": [
        "strong",
        "moderate"
      ],
      "type": "consolidated"
    },
    {
      "about": "both wallets' first SOL traces back to the same wallet through a few private wallets (every transfer on the path shown)",
      "alternative": "money changes hands: a common source a few transfers back can be a payment app, an OTC desk or a faucet the registry doesn't know",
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
      "family": "funding",
      "method": "money_paths",
      "strength": "moderate when each side is at most two transfers long and every wallet the money passed through funded three wallets or fewer; weak otherwise; never through an exchange, a service or a wallet that funded many",
      "strengths": [
        "moderate",
        "weak"
      ],
      "type": "funded_via"
    },
    {
      "about": "one wallet's SOL reached the other's first SOL a few transfers back, through private wallets (every transfer on the path shown)",
      "alternative": "money changes hands: a payment a few transfers back can have gone through people who don't know each other",
      "channel": "ownership",
      "error_rate": {
        "weak": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "family": "funding",
      "method": "money_paths",
      "strength": "weak: at least three transfers on one side; never through an exchange, a service or a wallet that funded many",
      "strengths": [
        "weak"
      ],
      "type": "funded_back"
    },
    {
      "about": "both wallets sent SOL to the same wallet, read and found to be neither an exchange, a deposit address nor a service",
      "alternative": "a person or a group collecting payments from several people (a shared purchase, a pool) receives from each of them",
      "channel": "ownership",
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
      "family": "transfer",
      "method": "money_paths",
      "strength": "strong when that wallet was paid by three wallets or fewer, moderate up to five, weak below the hub threshold",
      "strengths": [
        "strong",
        "moderate",
        "weak"
      ],
      "type": "common_sweep"
    },
    {
      "about": "both wallets paid into the same exchange deposit address (one that forwards what it receives to one exchange), at an exchange checked to give each customer its own address",
      "alternative": "a customer's deposit address can be paid by others (a payment, a withdrawal from elsewhere), and an address made to look like one (forwarding to an exchange) links whoever pays it",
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
      "family": "deposit",
      "method": "exchange_deposits",
      "strength": "strong when the deposit address was paid by three wallets or fewer, moderate up to five; none past five",
      "strengths": [
        "strong",
        "moderate"
      ],
      "type": "same_deposit"
    }
  ],
  "validated": true,
  "validation": {
    "cells": [],
    "data": null,
    "evidence": null,
    "failures": null,
    "from": null,
    "headline": null,
    "id": 13,
    "independence": null,
    "independent": [
      "holdings+settings",
      "holdings+timing",
      "settings+timing"
    ],
    "label_frequency": null,
    "links": {
      "json": "/api/community/forensics/validation",
      "markdown": "/api/community/forensics/validation.md"
    },
    "measured_at": "2026-12-22T14:14:35.540010Z",
    "minimums": null,
    "model": {
      "auc": null,
      "calibration_error": null,
      "export": null,
      "hash": null,
      "name": null,
      "passed": false,
      "reasons": null
    },
    "notes": null,
    "passed": [],
    "reasons": null,
    "split": null,
    "state": "measured",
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
} as const

/** X and Y: moving together (coordination). */
export const pairPublic = {
  "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
  "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
  "behaviour": {
    "public": true,
    "shown": true,
    "unvalidated": false,
    "words": null
  },
  "format": "ownership/2",
  "groups": [
    {
      "capped": false,
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
        "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
        "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
        "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
        "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_count": 10,
      "core": [
        "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
        "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
      ],
      "error_rate": {
        "co_entry": {
          "strong": {
            "base_rate": null,
            "measured_at": "2026-12-22T14:14:35.220858Z",
            "n": 200,
            "precision": 0.95,
            "value": 0.050000000000000044,
            "words": "at most 5.0% wrong in validation (200 pairs, measured 2026-12-22)"
          }
        },
        "co_excite": {
          "moderate": {
            "base_rate": null,
            "measured_at": "2026-12-22T14:14:35.500061Z",
            "n": 200,
            "precision": 0.92,
            "value": 0.07999999999999996,
            "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
          }
        },
        "rare_overlap": {
          "weak": {
            "base_rate": null,
            "measured_at": "2026-12-22T14:14:35.425587Z",
            "n": 200,
            "precision": 0.92,
            "value": 0.07999999999999996,
            "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
          }
        },
        "same_playbook": {
          "moderate": {
            "base_rate": null,
            "measured_at": "2026-12-22T14:14:35.444060Z",
            "n": 200,
            "precision": 0.92,
            "value": 0.07999999999999996,
            "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
          }
        },
        "same_settings": {
          "moderate": {
            "base_rate": null,
            "measured_at": "2026-12-22T14:14:35.388212Z",
            "n": 200,
            "precision": 0.93,
            "value": 0.06999999999999995,
            "words": "at most 7.0% wrong in validation (200 pairs, measured 2026-12-22)"
          }
        }
      },
      "families": [
        "overlap",
        "playbook",
        "settings",
        "timing"
      ],
      "id": "e0bb88848ed34851",
      "internal": false,
      "kind": "coordination",
      "links": [
        {
          "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
          "about": "both wallets entered the same coins within a few slots of each other, more often than chance allows",
          "alternative": "both may react to the same public signal (a launch, a listing, a post) with fast tools; timing shows coordination, never one owner",
          "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
          "base_rate": null,
          "channel": "coordination",
          "claim": "coordination, not ownership",
          "coins": [
            "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
            "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
            "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
            "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
            "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
            "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
            "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
            "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
            "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
            "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
          ],
          "coins_count": 10,
          "error_rate": {
            "base_rate": null,
            "measured_at": "2026-12-22T14:14:35.220858Z",
            "n": 200,
            "precision": 0.95,
            "value": 0.050000000000000044,
            "words": "at most 5.0% wrong in validation (200 pairs, measured 2026-12-22)"
          },
          "evidence": [
            "abababababababababababababababababababababababababababababababab"
          ],
          "family": "timing",
          "found": null,
          "internal": false,
          "method": "co_trading",
          "path": null,
          "statistic": {
            "a_first": 0,
            "b_first": 0,
            "delta_slots": 2,
            "expected": 1.5,
            "p": 5.918445352826328e-09,
            "q": 1.1836890705652656e-08,
            "same_slot": 10,
            "shared_coins": 10,
            "stratum": 1,
            "support": 10,
            "survives_any_coin": true
          },
          "strength": "strong",
          "tier": "behaviour",
          "txs": [
            "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
            "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
            "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
            "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
            "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
          ],
          "type": "co_entry",
          "via": null,
          "via_checked": null,
          "words": "7por…TeaQ and 7ktZ…iKFh entered 10 of the 10 coins both traded within 2 slots of each other (chance alone: about 1.5; 30 coins read)"
        },
        {
          "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
          "about": "one wallet traded the same coins within a lag of the other (seconds to minutes, not the same moment), in more coins than the coins' own crowds and the wallets' own timing allow",
          "alternative": "both may react, with different delays, to the same signals (a post, an alert, a price move) without acting together",
          "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
          "base_rate": null,
          "channel": "coordination",
          "claim": "coordination, not ownership",
          "coins": [
            "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
            "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
            "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
            "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
            "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
            "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
            "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
            "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
            "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
            "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
          ],
          "coins_count": 10,
          "error_rate": {
            "base_rate": null,
            "measured_at": "2026-12-22T14:14:35.500061Z",
            "n": 200,
            "precision": 0.92,
            "value": 0.07999999999999996,
            "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
          },
          "evidence": [
            "abababababababababababababababababababababababababababababababab"
          ],
          "family": "timing",
          "found": null,
          "internal": false,
          "method": "excitation",
          "path": null,
          "statistic": {
            "a_first": 0,
            "b_first": 0,
            "delta_slots": 13,
            "expected": 1.03,
            "p": 5.120000000000003e-10,
            "q": 1.0240000000000006e-09,
            "same_slot": 10,
            "shared_coins": 10,
            "stratum": 1,
            "support": 10,
            "survives_any_coin": true
          },
          "strength": "moderate",
          "tier": "behaviour",
          "txs": [
            "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
            "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
            "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
            "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
            "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
          ],
          "type": "co_excite",
          "via": null,
          "via_checked": null,
          "words": "7por…TeaQ and 7ktZ…iKFh traded 10 of the 10 coins both traded within 5 s of each other (chance alone: about 1.0; 30 coins read)"
        },
        {
          "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
          "about": "both wallets played the same coins the same uncommon way (entry timing, size, buys, exit timing, gain, share sold), more often than the coins' crowds and their own habits allow",
          "alternative": "the same trading app or strategy, set up the same way by different people",
          "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
          "base_rate": null,
          "channel": "coordination",
          "claim": "coordination, not ownership",
          "coins": [
            "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
            "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
            "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
            "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
            "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
            "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
            "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
            "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
            "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
            "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
          ],
          "coins_count": 10,
          "error_rate": {
            "base_rate": null,
            "measured_at": "2026-12-22T14:14:35.444060Z",
            "n": 200,
            "precision": 0.92,
            "value": 0.07999999999999996,
            "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
          },
          "evidence": [
            "abababababababababababababababababababababababababababababababab"
          ],
          "family": "playbook",
          "found": null,
          "internal": false,
          "method": "playbooks",
          "path": null,
          "statistic": {
            "a_first": 0,
            "b_first": 0,
            "delta_slots": 0,
            "expected": 4.42,
            "p": 0.00028233890675201026,
            "q": 0.0005646778135040205,
            "same_slot": 0,
            "shared_coins": 10,
            "stratum": 1,
            "support": 10,
            "survives_any_coin": true
          },
          "strength": "moderate",
          "tier": "behaviour",
          "txs": [
            "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
            "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
            "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
            "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
            "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
          ],
          "type": "same_playbook",
          "via": null,
          "via_checked": null,
          "words": "7por…TeaQ and 7ktZ…iKFh played 10 of the same coins the same uncommon way"
        },
        {
          "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
          "about": "both wallets' trades were sent with the same uncommon settings (compute limit and price, tip, programs, how token accounts were opened)",
          "alternative": "wallets set up with the same trading software and the same custom settings",
          "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
          "base_rate": 2,
          "channel": "coordination",
          "claim": "coordination, not ownership",
          "coins": [
            "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
          ],
          "coins_count": 1,
          "error_rate": {
            "base_rate": null,
            "measured_at": "2026-12-22T14:14:35.388212Z",
            "n": 200,
            "precision": 0.93,
            "value": 0.06999999999999995,
            "words": "at most 7.0% wrong in validation (200 pairs, measured 2026-12-22)"
          },
          "evidence": [
            "cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd"
          ],
          "family": "settings",
          "found": null,
          "internal": false,
          "method": "fingerprints",
          "path": null,
          "statistic": null,
          "strength": "moderate",
          "tier": "behaviour",
          "txs": [
            "4fFhrWA3xL89NuPV9wNbvPNZjbHTWa58A3MRTLSTzq9q1XeVxFN9KGGNbyULwym9ZZuS77LbJaZ2wabJXPgckm8q",
            "5gY84bkYamey3eQ9JKyKPeTtS69L42d6CZq6nucCtctWnGLgKMmToKZYrStH6tzfeub3VDqyzQsgJMetTy3j2Ytj"
          ],
          "type": "same_settings",
          "via": null,
          "via_checked": null,
          "words": "7por…TeaQ and 7ktZ…iKFh sent trades with the same uncommon settings (2 wallets use it)"
        },
        {
          "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
          "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
          "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
          "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
          "base_rate": null,
          "channel": "coordination",
          "claim": "coordination, not ownership",
          "coins": [
            "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
            "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
            "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
            "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
            "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
            "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
            "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
            "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
            "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
            "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
          ],
          "coins_count": 10,
          "error_rate": {
            "base_rate": null,
            "measured_at": "2026-12-22T14:14:35.425587Z",
            "n": 200,
            "precision": 0.92,
            "value": 0.07999999999999996,
            "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
          },
          "evidence": [
            "abababababababababababababababababababababababababababababababab"
          ],
          "family": "overlap",
          "found": null,
          "internal": false,
          "method": "overlap",
          "path": null,
          "statistic": {
            "a_first": 0,
            "b_first": 0,
            "delta_slots": 0,
            "expected": 1.8,
            "p": 0.006978003025527424,
            "q": 0.006978003025527424,
            "same_slot": 0,
            "shared_coins": 10,
            "stratum": 1,
            "support": 10,
            "survives_any_coin": false
          },
          "strength": "weak",
          "tier": "behaviour",
          "txs": [
            "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
            "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
            "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
            "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
            "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
          ],
          "type": "rare_overlap",
          "via": null,
          "via_checked": null,
          "words": "7por…TeaQ and 7ktZ…iKFh both traded 10 uncommon coins over 2 days (the rarest traded by 8 wallets)"
        }
      ],
      "links_shown": 5,
      "members": [
        "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
        "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
      ],
      "robustness": 1.0,
      "robustness_words": "holds with any one piece of its evidence left out",
      "size": 2,
      "strength": "strong",
      "types": [
        "co_entry",
        "co_excite",
        "rare_overlap",
        "same_playbook",
        "same_settings"
      ],
      "words": "2 wallets moving together: trading the same uncommon coins, playing coins the same way, the same uncommon trade settings and entering or selling the same coins within moments, across 10 coins (coordination, not ownership)"
    }
  ],
  "internal": false,
  "kind": "pair",
  "links": [
    {
      "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
      "about": "both wallets entered the same coins within a few slots of each other, more often than chance allows",
      "alternative": "both may react to the same public signal (a launch, a listing, a post) with fast tools; timing shows coordination, never one owner",
      "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
        "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
        "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
        "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
        "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_count": 10,
      "error_rate": {
        "base_rate": null,
        "measured_at": "2026-12-22T14:14:35.220858Z",
        "n": 200,
        "precision": 0.95,
        "value": 0.050000000000000044,
        "words": "at most 5.0% wrong in validation (200 pairs, measured 2026-12-22)"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "timing",
      "found": null,
      "internal": false,
      "method": "co_trading",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 2,
        "expected": 1.5,
        "p": 5.918445352826328e-09,
        "q": 1.1836890705652656e-08,
        "same_slot": 10,
        "shared_coins": 10,
        "stratum": 1,
        "support": 10,
        "survives_any_coin": true
      },
      "strength": "strong",
      "tier": "behaviour",
      "txs": [
        "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
        "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
        "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
        "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
        "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
      ],
      "type": "co_entry",
      "via": null,
      "via_checked": null,
      "words": "7por…TeaQ and 7ktZ…iKFh entered 10 of the 10 coins both traded within 2 slots of each other (chance alone: about 1.5; 30 coins read)"
    },
    {
      "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
      "about": "one wallet traded the same coins within a lag of the other (seconds to minutes, not the same moment), in more coins than the coins' own crowds and the wallets' own timing allow",
      "alternative": "both may react, with different delays, to the same signals (a post, an alert, a price move) without acting together",
      "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
        "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
        "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
        "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
        "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_count": 10,
      "error_rate": {
        "base_rate": null,
        "measured_at": "2026-12-22T14:14:35.500061Z",
        "n": 200,
        "precision": 0.92,
        "value": 0.07999999999999996,
        "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "timing",
      "found": null,
      "internal": false,
      "method": "excitation",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 13,
        "expected": 1.03,
        "p": 5.120000000000003e-10,
        "q": 1.0240000000000006e-09,
        "same_slot": 10,
        "shared_coins": 10,
        "stratum": 1,
        "support": 10,
        "survives_any_coin": true
      },
      "strength": "moderate",
      "tier": "behaviour",
      "txs": [
        "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
        "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
        "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
        "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
        "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
      ],
      "type": "co_excite",
      "via": null,
      "via_checked": null,
      "words": "7por…TeaQ and 7ktZ…iKFh traded 10 of the 10 coins both traded within 5 s of each other (chance alone: about 1.0; 30 coins read)"
    },
    {
      "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
      "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
      "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
      "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
        "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
        "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
        "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
        "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_count": 10,
      "error_rate": {
        "base_rate": null,
        "measured_at": "2026-12-22T14:14:35.425587Z",
        "n": 200,
        "precision": 0.92,
        "value": 0.07999999999999996,
        "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "overlap",
      "found": null,
      "internal": false,
      "method": "overlap",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 0,
        "expected": 1.8,
        "p": 0.006978003025527424,
        "q": 0.006978003025527424,
        "same_slot": 0,
        "shared_coins": 10,
        "stratum": 1,
        "support": 10,
        "survives_any_coin": false
      },
      "strength": "weak",
      "tier": "behaviour",
      "txs": [
        "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
        "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
        "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
        "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
        "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
      ],
      "type": "rare_overlap",
      "via": null,
      "via_checked": null,
      "words": "7por…TeaQ and 7ktZ…iKFh both traded 10 uncommon coins over 2 days (the rarest traded by 8 wallets)"
    },
    {
      "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
      "about": "both wallets played the same coins the same uncommon way (entry timing, size, buys, exit timing, gain, share sold), more often than the coins' crowds and their own habits allow",
      "alternative": "the same trading app or strategy, set up the same way by different people",
      "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
        "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
        "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
        "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
        "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_count": 10,
      "error_rate": {
        "base_rate": null,
        "measured_at": "2026-12-22T14:14:35.444060Z",
        "n": 200,
        "precision": 0.92,
        "value": 0.07999999999999996,
        "words": "at most 8.0% wrong in validation (200 pairs, measured 2026-12-22)"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "playbook",
      "found": null,
      "internal": false,
      "method": "playbooks",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 0,
        "expected": 4.42,
        "p": 0.00028233890675201026,
        "q": 0.0005646778135040205,
        "same_slot": 0,
        "shared_coins": 10,
        "stratum": 1,
        "support": 10,
        "survives_any_coin": true
      },
      "strength": "moderate",
      "tier": "behaviour",
      "txs": [
        "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
        "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
        "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
        "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
        "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
      ],
      "type": "same_playbook",
      "via": null,
      "via_checked": null,
      "words": "7por…TeaQ and 7ktZ…iKFh played 10 of the same coins the same uncommon way"
    },
    {
      "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
      "about": "both wallets' trades were sent with the same uncommon settings (compute limit and price, tip, programs, how token accounts were opened)",
      "alternative": "wallets set up with the same trading software and the same custom settings",
      "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
      "base_rate": 2,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_count": 1,
      "error_rate": {
        "base_rate": null,
        "measured_at": "2026-12-22T14:14:35.388212Z",
        "n": 200,
        "precision": 0.93,
        "value": 0.06999999999999995,
        "words": "at most 7.0% wrong in validation (200 pairs, measured 2026-12-22)"
      },
      "evidence": [
        "cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd"
      ],
      "family": "settings",
      "found": null,
      "internal": false,
      "method": "fingerprints",
      "path": null,
      "statistic": null,
      "strength": "moderate",
      "tier": "behaviour",
      "txs": [
        "4fFhrWA3xL89NuPV9wNbvPNZjbHTWa58A3MRTLSTzq9q1XeVxFN9KGGNbyULwym9ZZuS77LbJaZ2wabJXPgckm8q",
        "5gY84bkYamey3eQ9JKyKPeTtS69L42d6CZq6nucCtctWnGLgKMmToKZYrStH6tzfeub3VDqyzQsgJMetTy3j2Ytj"
      ],
      "type": "same_settings",
      "via": null,
      "via_checked": null,
      "words": "7por…TeaQ and 7ktZ…iKFh sent trades with the same uncommon settings (2 wallets use it)"
    }
  ],
  "run": {
    "built_at": "2026-12-20T12:00:00Z",
    "coins": 30,
    "from": "2026-12-06T12:00:00Z",
    "id": 1,
    "method": "ownership/2.1",
    "to": "2026-12-20T12:00:00Z",
    "wallets": 30
  },
  "sources": [
    "solana"
  ],
  "verdict": "coordination",
  "words": {
    "headline": "7ktZ…iKFh and 7por…TeaQ move together (coordination, not ownership).",
    "notes": [
      "Moving together is coordination, not ownership: wallets that act at the same moments may be run by different people using the same tools or reacting to the same signal. One owner is said only when a paper trail (funding, transfers, transactions signed together, a lookup table one controls) backs it."
    ]
  }
} as const

/** A and B: a paper trail. */
export const pairPaperTrail = {
  "a": "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
  "b": "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw",
  "behaviour": {
    "public": false,
    "shown": false,
    "unvalidated": false,
    "words": "Behavioural findings (wallets moving together) are being validated and aren't shown yet: they appear only once a published validation shows they are right at least 90% of the time with two independent kinds of evidence. Until then this page shows coverage, roles, trading facts and paper-trail links only."
  },
  "format": "ownership/2",
  "groups": [
    {
      "capped": false,
      "claim": "likely one operator: a paper trail joins them",
      "coins": [],
      "coins_count": 0,
      "core": [
        "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
        "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw"
      ],
      "error_rate": {
        "funded": {
          "strong": {
            "value": null,
            "words": "not yet measured"
          }
        }
      },
      "families": [
        "funding"
      ],
      "id": "da59091e3e72a979",
      "internal": false,
      "kind": "ownership",
      "links": [
        {
          "a": "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
          "about": "one wallet sent the other its first SOL",
          "alternative": "anyone can send a wallet its first SOL: a friend, a payment, a giveaway",
          "b": "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw",
          "base_rate": 1,
          "channel": "ownership",
          "claim": "a paper trail between them",
          "coins": [],
          "coins_count": 0,
          "error_rate": {
            "value": null,
            "words": "not yet measured"
          },
          "evidence": [
            "0909"
          ],
          "family": "funding",
          "found": null,
          "internal": false,
          "method": "funding",
          "path": null,
          "statistic": null,
          "strength": "strong",
          "tier": "paper_trail",
          "txs": [
            "fund-8AQLAv"
          ],
          "type": "funded",
          "via": null,
          "via_checked": null,
          "words": "86V3…SysE sent 8AQL…CKBw its first SOL"
        }
      ],
      "links_shown": 1,
      "members": [
        "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
        "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw"
      ],
      "robustness": 0.0,
      "robustness_words": "rests on one piece of evidence",
      "size": 2,
      "strength": "strong",
      "types": [
        "funded"
      ],
      "words": "2 wallets joined by a paper trail: funding (first SOL)"
    }
  ],
  "internal": false,
  "kind": "pair",
  "links": [
    {
      "a": "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
      "about": "one wallet sent the other its first SOL",
      "alternative": "anyone can send a wallet its first SOL: a friend, a payment, a giveaway",
      "b": "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw",
      "base_rate": 1,
      "channel": "ownership",
      "claim": "a paper trail between them",
      "coins": [],
      "coins_count": 0,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "0909"
      ],
      "family": "funding",
      "found": null,
      "internal": false,
      "method": "funding",
      "path": null,
      "statistic": null,
      "strength": "strong",
      "tier": "paper_trail",
      "txs": [
        "fund-8AQLAv"
      ],
      "type": "funded",
      "via": null,
      "via_checked": null,
      "words": "86V3…SysE sent 8AQL…CKBw its first SOL"
    }
  ],
  "run": {
    "built_at": "2026-12-20T12:00:00Z",
    "coins": 30,
    "from": "2026-12-06T12:00:00Z",
    "id": 1,
    "method": "ownership/2.1",
    "to": "2026-12-20T12:00:00Z",
    "wallets": 30
  },
  "sources": [
    "solana"
  ],
  "verdict": "paper_trail",
  "words": {
    "headline": "86V3…SysE and 8AQL…CKBw are joined by a paper trail.",
    "notes": [
      "Behavioural findings (wallets moving together) are being validated and aren't shown yet: they appear only once a published validation shows they are right at least 90% of the time with two independent kinds of evidence. Until then this page shows coverage, roles, trading facts and paper-trail links only.",
      "Moving together is coordination, not ownership: wallets that act at the same moments may be run by different people using the same tools or reacting to the same signal. One owner is said only when a paper trail (funding, transfers, transactions signed together, a lookup table one controls) backs it."
    ]
  }
} as const

/** Two wallets with no direct link, in one paper-trail group through a third (a stored run made by hand). */
export const pairGroup = {
  "a": "7tj9biW3KRJ7EEWmVUGigHiouCTXhV2dzcyvwma7Cyu7",
  "b": "7xeSk1y3uibLNKmGvmbdyAVa9MfjNYiTZ2eb19chxKDp",
  "behaviour": {
    "public": true,
    "shown": true,
    "unvalidated": false,
    "words": null
  },
  "format": "ownership/2",
  "groups": [
    {
      "capped": false,
      "claim": "likely one operator: a paper trail joins them",
      "coins": [],
      "coins_count": 0,
      "core": [
        "82ZjtKS4W1tZWR1nN4vZG3GLPWsw3cQH7SKF4XfJheYX",
        "7tj9biW3KRJ7EEWmVUGigHiouCTXhV2dzcyvwma7Cyu7"
      ],
      "error_rate": {
        "funded": {
          "strong": {
            "value": null,
            "words": "not yet measured"
          }
        }
      },
      "families": [
        "funding"
      ],
      "id": "own3",
      "internal": false,
      "kind": "ownership",
      "links": [
        {
          "a": "82ZjtKS4W1tZWR1nN4vZG3GLPWsw3cQH7SKF4XfJheYX",
          "about": "one wallet sent the other its first SOL",
          "alternative": "anyone can send a wallet its first SOL: a friend, a payment, a giveaway",
          "b": "7tj9biW3KRJ7EEWmVUGigHiouCTXhV2dzcyvwma7Cyu7",
          "base_rate": null,
          "channel": "ownership",
          "claim": "a paper trail between them",
          "coins": [],
          "coins_count": 0,
          "error_rate": {
            "value": null,
            "words": "not yet measured"
          },
          "evidence": [],
          "family": "funding",
          "found": null,
          "internal": false,
          "method": "funding",
          "path": null,
          "statistic": null,
          "strength": "strong",
          "tier": "paper_trail",
          "txs": [
            "7V22ZSSpc7LhxGNdni39Z6uhq6fcjbtiJRgGGbqjExhJSdbGAkgXbyDPAFZHB1jV6FbJ8C35F3KhtAMekZaf6Xi"
          ],
          "type": "funded",
          "via": null,
          "via_checked": null,
          "words": "funded between them"
        },
        {
          "a": "82ZjtKS4W1tZWR1nN4vZG3GLPWsw3cQH7SKF4XfJheYX",
          "about": "one wallet sent the other its first SOL",
          "alternative": "anyone can send a wallet its first SOL: a friend, a payment, a giveaway",
          "b": "7xeSk1y3uibLNKmGvmbdyAVa9MfjNYiTZ2eb19chxKDp",
          "base_rate": null,
          "channel": "ownership",
          "claim": "a paper trail between them",
          "coins": [],
          "coins_count": 0,
          "error_rate": {
            "value": null,
            "words": "not yet measured"
          },
          "evidence": [],
          "family": "funding",
          "found": null,
          "internal": false,
          "method": "funding",
          "path": null,
          "statistic": null,
          "strength": "strong",
          "tier": "paper_trail",
          "txs": [
            "2xbhoFZH7cWFBwUPnG4YVYDKA3fo2oSBRDyAXgEs9Tmgptcw17nQ2eeLNNxL3m4kqAXfdenabmwg3skb7pRGX67a"
          ],
          "type": "funded",
          "via": null,
          "via_checked": null,
          "words": "funded between them"
        }
      ],
      "links_shown": 2,
      "members": [
        "82ZjtKS4W1tZWR1nN4vZG3GLPWsw3cQH7SKF4XfJheYX",
        "7tj9biW3KRJ7EEWmVUGigHiouCTXhV2dzcyvwma7Cyu7",
        "7xeSk1y3uibLNKmGvmbdyAVa9MfjNYiTZ2eb19chxKDp"
      ],
      "robustness": 1.0,
      "robustness_words": "holds together with any one member left out",
      "size": 3,
      "strength": "strong",
      "types": [
        "funded"
      ],
      "words": "3 wallets"
    }
  ],
  "internal": false,
  "kind": "pair",
  "links": [],
  "run": {
    "built_at": "2026-12-20T12:00:00Z",
    "coins": 1,
    "from": "2026-12-06T12:00:00Z",
    "id": 1,
    "method": "test",
    "to": "2026-12-20T12:00:00Z",
    "wallets": 1
  },
  "sources": [
    "solana"
  ],
  "verdict": "paper_trail",
  "words": {
    "headline": "7tj9…Cyu7 and 7xeS…xKDp are joined by a paper trail (in one group, through its other members).",
    "notes": [
      "Moving together is coordination, not ownership: wallets that act at the same moments may be run by different people using the same tools or reacting to the same signal. One owner is said only when a paper trail (funding, transfers, transactions signed together, a lookup table one controls) backs it."
    ]
  }
} as const

/** Coin C3 after the tape dropped it: expired, never zero buyers. */
export const coinExpired = {
  "behaviour": {
    "public": false,
    "shown": false,
    "unvalidated": false,
    "words": "Behavioural findings (wallets moving together) are being validated and aren't shown yet: they appear only once a published validation shows they are right at least 90% of the time with two independent kinds of evidence. Until then this page shows coverage, roles, trading facts and paper-trail links only."
  },
  "buyers": [],
  "buyers_total": null,
  "coverage": {
    "expired": true,
    "read": false,
    "windows": [
      {
        "from": "2026-12-19T08:00:00Z",
        "kind": "pool_first",
        "state": "expired",
        "swaps": 10,
        "to": "2026-12-19T08:15:00Z"
      }
    ],
    "words": [
      "the pool's first minutes: read, but older than the tape keeps (60 days): expired, not quiet"
    ]
  },
  "early_buying": {
    "roles": [],
    "sol": null,
    "wallets": null,
    "words": "expired: no longer on the tape"
  },
  "edges": [],
  "edges_cut": false,
  "format": "ownership/2",
  "graduated_at": "2026-12-19T08:00:00Z",
  "groups": {
    "coordination": [],
    "ownership": []
  },
  "internal": false,
  "kind": "coin",
  "mint": "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
  "ownership_map": null,
  "pool": "4ahfaxgYLok1PoFu7qHhRPuRwR9fhNPTcdKn69Nkbf6U",
  "run": {
    "built_at": "2026-12-20T12:00:00Z",
    "coins": 30,
    "from": "2026-12-06T12:00:00Z",
    "id": 1,
    "method": "ownership/2.1",
    "to": "2026-12-20T12:00:00Z",
    "wallets": 30
  },
  "sources": [
    "solana"
  ],
  "symbol": "C3",
  "trades": [],
  "trades_cut": false,
  "words": {
    "headline": "This coin's early trading is older than the tape keeps (60 days): expired, not quiet.",
    "notes": [
      "Behavioural findings (wallets moving together) are being validated and aren't shown yet: they appear only once a published validation shows they are right at least 90% of the time with two independent kinds of evidence. Until then this page shows coverage, roles, trading facts and paper-trail links only.",
      "Moving together is coordination, not ownership: wallets that act at the same moments may be run by different people using the same tools or reacting to the same signal. One owner is said only when a paper trail (funding, transfers, transactions signed together, a lookup table one controls) backs it."
    ]
  }
} as const

/** Coin C3's map and timeline as a holder sees it before behaviour is validated: its buyers (A named its creator), their swaps, the paper trail among them. */
export const coinVisualVisitor = {
  "behaviour": {
    "public": false,
    "shown": false,
    "unvalidated": false,
    "words": "Behavioural findings (wallets moving together) are being validated and aren't shown yet: they appear only once a published validation shows they are right at least 90% of the time with two independent kinds of evidence. Until then this page shows coverage, roles, trading facts and paper-trail links only."
  },
  "buyers": [
    {
      "buys": 1,
      "creator": false,
      "first_s": 124.4,
      "groups": [],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "7ktZ…iKFh",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 124.4,
      "groups": [],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "7por…TeaQ",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 0.0,
      "groups": [],
      "left_out": true,
      "role": "sniper",
      "roles": [
        "sniper",
        "every_launch"
      ],
      "sells": 0,
      "short": "7tj9…Cyu7",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "7tj9biW3KRJ7EEWmVUGigHiouCTXhV2dzcyvwma7Cyu7"
    },
    {
      "buys": 1,
      "creator": true,
      "first_s": 320.0,
      "groups": [
        "da59091e3e72a979"
      ],
      "left_out": false,
      "role": "creator",
      "roles": [],
      "sells": 0,
      "short": "86V3…SysE",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 600.0,
      "groups": [
        "da59091e3e72a979"
      ],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "8AQL…CKBw",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 58.8,
      "groups": [],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "Bswb…Hdvp",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "Bswb3UyeD1pUTaGiE6WvqwFpJZsQSEY1xhJePCDTHdvp"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 143.6,
      "groups": [],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "C9cm…GyDe",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "C9cmcgqgaD1P1wGjyHpc1SLsHCiD8VHJCKyGciPrGyDe"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 228.4,
      "groups": [],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "CRHx…GJWU",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "CRHxBthiwQCHaJGmiV8HAwRvFqZ1pk2aRxdtrEaFGJWU"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 313.2,
      "groups": [],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "Cgy8…FdoJ",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "Cgy8m6ZmJbPC8fGoTgRxLSWyEUPpWzmrfbJX5kkeFdoJ"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 398.0,
      "groups": [],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "CxeK…Ey68",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "CxeKLJRofna6h2GqCsjdVwc2D7EdDFX8uDy9KGw3Ey68"
    }
  ],
  "buyers_total": 10,
  "coverage": {
    "expired": false,
    "read": true,
    "windows": [
      {
        "from": "2026-12-19T08:00:00Z",
        "kind": "pool_first",
        "state": "done",
        "swaps": 10,
        "to": "2026-12-19T08:15:00Z"
      }
    ],
    "words": [
      "the pool's first minutes: read (10 swaps)"
    ]
  },
  "early_buying": {
    "roles": [
      {
        "early_buying_pct": 10.0,
        "role": "every_launch",
        "wallets": 1
      },
      {
        "early_buying_pct": 10.0,
        "role": "sniper",
        "wallets": 1
      }
    ],
    "sol": 1.0,
    "wallets": 10
  },
  "edges": [
    {
      "a": "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
      "about": "one wallet sent the other its first SOL",
      "alternative": "anyone can send a wallet its first SOL: a friend, a payment, a giveaway",
      "b": "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw",
      "base_rate": 1,
      "channel": "ownership",
      "claim": "a paper trail between them",
      "coins": [],
      "coins_count": 0,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "0909"
      ],
      "family": "funding",
      "found": null,
      "internal": false,
      "method": "funding",
      "path": null,
      "statistic": null,
      "strength": "strong",
      "tier": "paper_trail",
      "txs": [
        "fund-8AQLAv"
      ],
      "type": "funded",
      "via": null,
      "via_checked": null,
      "words": "86V3…SysE sent 8AQL…CKBw its first SOL"
    }
  ],
  "edges_cut": false,
  "format": "ownership/2",
  "graduated_at": "2026-12-19T08:00:00Z",
  "groups": {
    "coordination": [],
    "ownership": [
      {
        "capped": false,
        "claim": "likely one operator: a paper trail joins them",
        "coins": [],
        "coins_count": 0,
        "core": [
          "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
          "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw"
        ],
        "early_buying_pct": 20.0,
        "error_rate": {
          "funded": {
            "strong": {
              "value": null,
              "words": "not yet measured"
            }
          }
        },
        "families": [
          "funding"
        ],
        "id": "da59091e3e72a979",
        "internal": false,
        "kind": "ownership",
        "links": [
          {
            "a": "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
            "about": "one wallet sent the other its first SOL",
            "alternative": "anyone can send a wallet its first SOL: a friend, a payment, a giveaway",
            "b": "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw",
            "base_rate": 1,
            "channel": "ownership",
            "claim": "a paper trail between them",
            "coins": [],
            "coins_count": 0,
            "error_rate": {
              "value": null,
              "words": "not yet measured"
            },
            "evidence": [
              "0909"
            ],
            "family": "funding",
            "found": null,
            "internal": false,
            "method": "funding",
            "path": null,
            "statistic": null,
            "strength": "strong",
            "tier": "paper_trail",
            "txs": [
              "fund-8AQLAv"
            ],
            "type": "funded",
            "via": null,
            "via_checked": null,
            "words": "86V3…SysE sent 8AQL…CKBw its first SOL"
          }
        ],
        "links_shown": 1,
        "members": [
          "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
          "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw"
        ],
        "members_here": 2,
        "robustness": 0.0,
        "robustness_words": "rests on one piece of evidence",
        "size": 2,
        "strength": "strong",
        "types": [
          "funded"
        ],
        "words": "2 wallets joined by a paper trail: funding (first SOL)"
      }
    ]
  },
  "internal": false,
  "kind": "coin",
  "mint": "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
  "ownership_map": {
    "built_at": "2026-12-22T14:15:39.897927Z",
    "largest_entity_pct": null,
    "largest_entity_wallets": null,
    "largest_wallet_pct": null,
    "nakamoto": null,
    "slot": 1,
    "stage": "15m",
    "url": "/api/v1/ownership/swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC"
  },
  "pool": "4ahfaxgYLok1PoFu7qHhRPuRwR9fhNPTcdKn69Nkbf6U",
  "run": {
    "built_at": "2026-12-20T12:00:00Z",
    "coins": 30,
    "from": "2026-12-06T12:00:00Z",
    "id": 1,
    "method": "ownership/2.1",
    "to": "2026-12-20T12:00:00Z",
    "wallets": 30
  },
  "sources": [
    "solana"
  ],
  "symbol": "C3",
  "trades": [
    {
      "side": "buy",
      "sol": 0.1,
      "t": 0.0,
      "wallet": "7tj9biW3KRJ7EEWmVUGigHiouCTXhV2dzcyvwma7Cyu7"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 58.8,
      "wallet": "Bswb3UyeD1pUTaGiE6WvqwFpJZsQSEY1xhJePCDTHdvp"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 124.4,
      "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 124.4,
      "wallet": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 143.6,
      "wallet": "C9cmcgqgaD1P1wGjyHpc1SLsHCiD8VHJCKyGciPrGyDe"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 228.4,
      "wallet": "CRHxBthiwQCHaJGmiV8HAwRvFqZ1pk2aRxdtrEaFGJWU"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 313.2,
      "wallet": "Cgy8m6ZmJbPC8fGoTgRxLSWyEUPpWzmrfbJX5kkeFdoJ"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 320.0,
      "wallet": "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 398.0,
      "wallet": "CxeKLJRofna6h2GqCsjdVwc2D7EdDFX8uDy9KGw3Ey68"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 600.0,
      "wallet": "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw"
    }
  ],
  "trades_cut": false,
  "words": {
    "headline": "10 wallets bought in the windows read; 1 group joined by a paper trail among them.",
    "notes": [
      "Behavioural findings (wallets moving together) are being validated and aren't shown yet: they appear only once a published validation shows they are right at least 90% of the time with two independent kinds of evidence. Until then this page shows coverage, roles, trading facts and paper-trail links only.",
      "Moving together is coordination, not ownership: wallets that act at the same moments may be run by different people using the same tools or reacting to the same signal. One owner is said only when a paper trail (funding, transfers, transactions signed together, a lookup table one controls) backs it."
    ]
  }
} as const

/** The same with the owner's token: X and Y moving together too, marked internal. */
export const coinVisualOwner = {
  "behaviour": {
    "public": false,
    "shown": true,
    "unvalidated": false,
    "words": null
  },
  "buyers": [
    {
      "buys": 1,
      "creator": false,
      "first_s": 124.4,
      "groups": [
        "e0bb88848ed34851"
      ],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "7ktZ…iKFh",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 124.4,
      "groups": [
        "e0bb88848ed34851"
      ],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "7por…TeaQ",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 0.0,
      "groups": [],
      "left_out": true,
      "role": "sniper",
      "roles": [
        "sniper",
        "every_launch"
      ],
      "sells": 0,
      "short": "7tj9…Cyu7",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "7tj9biW3KRJ7EEWmVUGigHiouCTXhV2dzcyvwma7Cyu7"
    },
    {
      "buys": 1,
      "creator": true,
      "first_s": 320.0,
      "groups": [
        "da59091e3e72a979"
      ],
      "left_out": false,
      "role": "creator",
      "roles": [],
      "sells": 0,
      "short": "86V3…SysE",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 600.0,
      "groups": [
        "da59091e3e72a979"
      ],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "8AQL…CKBw",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 58.8,
      "groups": [],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "Bswb…Hdvp",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "Bswb3UyeD1pUTaGiE6WvqwFpJZsQSEY1xhJePCDTHdvp"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 143.6,
      "groups": [],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "C9cm…GyDe",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "C9cmcgqgaD1P1wGjyHpc1SLsHCiD8VHJCKyGciPrGyDe"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 228.4,
      "groups": [],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "CRHx…GJWU",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "CRHxBthiwQCHaJGmiV8HAwRvFqZ1pk2aRxdtrEaFGJWU"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 313.2,
      "groups": [],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "Cgy8…FdoJ",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "Cgy8m6ZmJbPC8fGoTgRxLSWyEUPpWzmrfbJX5kkeFdoJ"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 398.0,
      "groups": [],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "CxeK…Ey68",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "CxeKLJRofna6h2GqCsjdVwc2D7EdDFX8uDy9KGw3Ey68"
    }
  ],
  "buyers_total": 10,
  "coverage": {
    "expired": false,
    "read": true,
    "windows": [
      {
        "from": "2026-12-19T08:00:00Z",
        "kind": "pool_first",
        "state": "done",
        "swaps": 10,
        "to": "2026-12-19T08:15:00Z"
      }
    ],
    "words": [
      "the pool's first minutes: read (10 swaps)"
    ]
  },
  "early_buying": {
    "roles": [
      {
        "early_buying_pct": 10.0,
        "role": "every_launch",
        "wallets": 1
      },
      {
        "early_buying_pct": 10.0,
        "role": "sniper",
        "wallets": 1
      }
    ],
    "sol": 1.0,
    "wallets": 10
  },
  "edges": [
    {
      "a": "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
      "about": "one wallet sent the other its first SOL",
      "alternative": "anyone can send a wallet its first SOL: a friend, a payment, a giveaway",
      "b": "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw",
      "base_rate": 1,
      "channel": "ownership",
      "claim": "a paper trail between them",
      "coins": [],
      "coins_count": 0,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "0909"
      ],
      "family": "funding",
      "found": null,
      "internal": false,
      "method": "funding",
      "path": null,
      "statistic": null,
      "strength": "strong",
      "tier": "paper_trail",
      "txs": [
        "fund-8AQLAv"
      ],
      "type": "funded",
      "via": null,
      "via_checked": null,
      "words": "86V3…SysE sent 8AQL…CKBw its first SOL"
    },
    {
      "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
      "about": "both wallets entered the same coins within a few slots of each other, more often than chance allows",
      "alternative": "both may react to the same public signal (a launch, a listing, a post) with fast tools; timing shows coordination, never one owner",
      "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
        "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
        "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
        "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
        "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_count": 10,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "timing",
      "found": null,
      "internal": true,
      "method": "co_trading",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 2,
        "expected": 1.5,
        "p": 5.918445352826328e-09,
        "q": 1.1836890705652656e-08,
        "same_slot": 10,
        "shared_coins": 10,
        "stratum": 1,
        "support": 10,
        "survives_any_coin": true
      },
      "strength": "strong",
      "tier": "behaviour",
      "txs": [
        "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
        "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
        "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
        "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
        "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa",
        "4V6mkj6fqXEeE8E5d2cC3HXHLCbw2gAMMzunnuwf6VyDxmmQmA3CkRBWeCwozatRFMfZApscbiRoefBmJgHKqr9B",
        "4nzUg2kjj83Acc2o8MjpUpiA6M3a6VLsJKt9ET7iPyL9KZP1bP3pv2Kk4z5qpLvDUfQbcspp17WKvPxZveM89eho",
        "5CSXJbtFZfXEaXpPCNQVpWJu3ea4GRDxVCMXTPnicfYKR4KzMVvHfy4XeCQzuYCF9KPTTVUzwVaz9g5pyeCnX5Mg",
        "5GvGaEeMfgCVVmJ9SrRJn8Qj3McRi12aQrU8ab9ourqbPKzNGAzzagpQg3qyrDkhdqMi9aEngSgB9zgKtpbLLwbM",
        "5XCKdVpUYcNcKNZog6hwR2JFkgsw2PiL9rarqaEdXzG3EZaW3Y4mo93FKiYzZXtpAqUyFXf9wEsStr4hVraX2en2",
        "5urAAhSQF25GEzmCgWXLNryknZcHQv8hpn8UBnhFKdvkxHVUwFnb5b3SyVWSF7K9xxtjLSqbjJMA3ub4VvVdrBnq",
        "6wjDCfDU6dS9AEoLWt6C3HP59cLrtJotLkbbFLojSGco1ZwqPJJF4maty25VvCpi9WSeYaFFNnjBvnmkZK3Wsvz",
        "7eWinWZemB5wqCXpDxxQ8Gu1QsLVpuaFUJHKuwf9qA8B84YeExRKt28GeiGV2Ps6VkWEibADZmWExv7ahqXEtEC",
        "PvUwSS3HJTSxXNP9QrcaQ2o916c1kQH68xNABiGr64nR69k1KuqtmdjNrGNSBbKaLkqGjcQpoWRNAKXP7BHe1Uc",
        "TBN6r6vV6aWr6tyFXTXDq8xwApj3ngqz8rzUpzG4LbXaKwXBc4pcEQSQdp768htPvmhWwMj345cZRNvpewHYPBs",
        "qhubHWFnAb62vWz5T52CeEKS1WpiAhcmRA1tCZqFgVbqnKSkSY5VhgZZAs6NQZioTDzH3BkNgddCDCcyimN24WQ"
      ],
      "type": "co_entry",
      "via": null,
      "via_checked": null,
      "words": "7por…TeaQ and 7ktZ…iKFh entered 10 of the 10 coins both traded within 2 slots of each other (chance alone: about 1.5; 30 coins read)"
    },
    {
      "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
      "about": "one wallet traded the same coins within a lag of the other (seconds to minutes, not the same moment), in more coins than the coins' own crowds and the wallets' own timing allow",
      "alternative": "both may react, with different delays, to the same signals (a post, an alert, a price move) without acting together",
      "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
        "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
        "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
        "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
        "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_count": 10,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "timing",
      "found": null,
      "internal": true,
      "method": "excitation",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 13,
        "expected": 1.03,
        "p": 5.120000000000003e-10,
        "q": 1.0240000000000006e-09,
        "same_slot": 10,
        "shared_coins": 10,
        "stratum": 1,
        "support": 10,
        "survives_any_coin": true
      },
      "strength": "moderate",
      "tier": "behaviour",
      "txs": [
        "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
        "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
        "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
        "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
        "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa",
        "4V6mkj6fqXEeE8E5d2cC3HXHLCbw2gAMMzunnuwf6VyDxmmQmA3CkRBWeCwozatRFMfZApscbiRoefBmJgHKqr9B",
        "4nzUg2kjj83Acc2o8MjpUpiA6M3a6VLsJKt9ET7iPyL9KZP1bP3pv2Kk4z5qpLvDUfQbcspp17WKvPxZveM89eho",
        "5CSXJbtFZfXEaXpPCNQVpWJu3ea4GRDxVCMXTPnicfYKR4KzMVvHfy4XeCQzuYCF9KPTTVUzwVaz9g5pyeCnX5Mg",
        "5GvGaEeMfgCVVmJ9SrRJn8Qj3McRi12aQrU8ab9ourqbPKzNGAzzagpQg3qyrDkhdqMi9aEngSgB9zgKtpbLLwbM",
        "5XCKdVpUYcNcKNZog6hwR2JFkgsw2PiL9rarqaEdXzG3EZaW3Y4mo93FKiYzZXtpAqUyFXf9wEsStr4hVraX2en2",
        "5urAAhSQF25GEzmCgWXLNryknZcHQv8hpn8UBnhFKdvkxHVUwFnb5b3SyVWSF7K9xxtjLSqbjJMA3ub4VvVdrBnq",
        "6wjDCfDU6dS9AEoLWt6C3HP59cLrtJotLkbbFLojSGco1ZwqPJJF4maty25VvCpi9WSeYaFFNnjBvnmkZK3Wsvz",
        "7eWinWZemB5wqCXpDxxQ8Gu1QsLVpuaFUJHKuwf9qA8B84YeExRKt28GeiGV2Ps6VkWEibADZmWExv7ahqXEtEC",
        "PvUwSS3HJTSxXNP9QrcaQ2o916c1kQH68xNABiGr64nR69k1KuqtmdjNrGNSBbKaLkqGjcQpoWRNAKXP7BHe1Uc",
        "TBN6r6vV6aWr6tyFXTXDq8xwApj3ngqz8rzUpzG4LbXaKwXBc4pcEQSQdp768htPvmhWwMj345cZRNvpewHYPBs",
        "qhubHWFnAb62vWz5T52CeEKS1WpiAhcmRA1tCZqFgVbqnKSkSY5VhgZZAs6NQZioTDzH3BkNgddCDCcyimN24WQ"
      ],
      "type": "co_excite",
      "via": null,
      "via_checked": null,
      "words": "7por…TeaQ and 7ktZ…iKFh traded 10 of the 10 coins both traded within 5 s of each other (chance alone: about 1.0; 30 coins read)"
    },
    {
      "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
      "about": "both wallets played the same coins the same uncommon way (entry timing, size, buys, exit timing, gain, share sold), more often than the coins' crowds and their own habits allow",
      "alternative": "the same trading app or strategy, set up the same way by different people",
      "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
        "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
        "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
        "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
        "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_count": 10,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "playbook",
      "found": null,
      "internal": true,
      "method": "playbooks",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 0,
        "expected": 4.42,
        "p": 0.00028233890675201026,
        "q": 0.0005646778135040205,
        "same_slot": 0,
        "shared_coins": 10,
        "stratum": 1,
        "support": 10,
        "survives_any_coin": true
      },
      "strength": "moderate",
      "tier": "behaviour",
      "txs": [
        "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
        "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
        "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
        "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
        "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa",
        "4V6mkj6fqXEeE8E5d2cC3HXHLCbw2gAMMzunnuwf6VyDxmmQmA3CkRBWeCwozatRFMfZApscbiRoefBmJgHKqr9B",
        "4nzUg2kjj83Acc2o8MjpUpiA6M3a6VLsJKt9ET7iPyL9KZP1bP3pv2Kk4z5qpLvDUfQbcspp17WKvPxZveM89eho",
        "5CSXJbtFZfXEaXpPCNQVpWJu3ea4GRDxVCMXTPnicfYKR4KzMVvHfy4XeCQzuYCF9KPTTVUzwVaz9g5pyeCnX5Mg",
        "5GvGaEeMfgCVVmJ9SrRJn8Qj3McRi12aQrU8ab9ourqbPKzNGAzzagpQg3qyrDkhdqMi9aEngSgB9zgKtpbLLwbM",
        "5XCKdVpUYcNcKNZog6hwR2JFkgsw2PiL9rarqaEdXzG3EZaW3Y4mo93FKiYzZXtpAqUyFXf9wEsStr4hVraX2en2",
        "5urAAhSQF25GEzmCgWXLNryknZcHQv8hpn8UBnhFKdvkxHVUwFnb5b3SyVWSF7K9xxtjLSqbjJMA3ub4VvVdrBnq",
        "6wjDCfDU6dS9AEoLWt6C3HP59cLrtJotLkbbFLojSGco1ZwqPJJF4maty25VvCpi9WSeYaFFNnjBvnmkZK3Wsvz",
        "7eWinWZemB5wqCXpDxxQ8Gu1QsLVpuaFUJHKuwf9qA8B84YeExRKt28GeiGV2Ps6VkWEibADZmWExv7ahqXEtEC",
        "PvUwSS3HJTSxXNP9QrcaQ2o916c1kQH68xNABiGr64nR69k1KuqtmdjNrGNSBbKaLkqGjcQpoWRNAKXP7BHe1Uc",
        "TBN6r6vV6aWr6tyFXTXDq8xwApj3ngqz8rzUpzG4LbXaKwXBc4pcEQSQdp768htPvmhWwMj345cZRNvpewHYPBs",
        "qhubHWFnAb62vWz5T52CeEKS1WpiAhcmRA1tCZqFgVbqnKSkSY5VhgZZAs6NQZioTDzH3BkNgddCDCcyimN24WQ"
      ],
      "type": "same_playbook",
      "via": null,
      "via_checked": null,
      "words": "7por…TeaQ and 7ktZ…iKFh played 10 of the same coins the same uncommon way"
    },
    {
      "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
      "about": "both wallets' trades were sent with the same uncommon settings (compute limit and price, tip, programs, how token accounts were opened)",
      "alternative": "wallets set up with the same trading software and the same custom settings",
      "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
      "base_rate": 2,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_count": 1,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd"
      ],
      "family": "settings",
      "found": null,
      "internal": true,
      "method": "fingerprints",
      "path": null,
      "statistic": null,
      "strength": "moderate",
      "tier": "behaviour",
      "txs": [
        "4fFhrWA3xL89NuPV9wNbvPNZjbHTWa58A3MRTLSTzq9q1XeVxFN9KGGNbyULwym9ZZuS77LbJaZ2wabJXPgckm8q",
        "5gY84bkYamey3eQ9JKyKPeTtS69L42d6CZq6nucCtctWnGLgKMmToKZYrStH6tzfeub3VDqyzQsgJMetTy3j2Ytj"
      ],
      "type": "same_settings",
      "via": null,
      "via_checked": null,
      "words": "7por…TeaQ and 7ktZ…iKFh sent trades with the same uncommon settings (2 wallets use it)"
    },
    {
      "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
      "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
      "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
      "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
        "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
        "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
        "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
        "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_count": 10,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "overlap",
      "found": null,
      "internal": true,
      "method": "overlap",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 0,
        "expected": 1.8,
        "p": 0.006978003025527424,
        "q": 0.006978003025527424,
        "same_slot": 0,
        "shared_coins": 10,
        "stratum": 1,
        "support": 10,
        "survives_any_coin": false
      },
      "strength": "weak",
      "tier": "behaviour",
      "txs": [
        "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
        "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
        "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
        "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
        "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa",
        "4V6mkj6fqXEeE8E5d2cC3HXHLCbw2gAMMzunnuwf6VyDxmmQmA3CkRBWeCwozatRFMfZApscbiRoefBmJgHKqr9B",
        "4nzUg2kjj83Acc2o8MjpUpiA6M3a6VLsJKt9ET7iPyL9KZP1bP3pv2Kk4z5qpLvDUfQbcspp17WKvPxZveM89eho",
        "5CSXJbtFZfXEaXpPCNQVpWJu3ea4GRDxVCMXTPnicfYKR4KzMVvHfy4XeCQzuYCF9KPTTVUzwVaz9g5pyeCnX5Mg",
        "5GvGaEeMfgCVVmJ9SrRJn8Qj3McRi12aQrU8ab9ourqbPKzNGAzzagpQg3qyrDkhdqMi9aEngSgB9zgKtpbLLwbM",
        "5XCKdVpUYcNcKNZog6hwR2JFkgsw2PiL9rarqaEdXzG3EZaW3Y4mo93FKiYzZXtpAqUyFXf9wEsStr4hVraX2en2",
        "5urAAhSQF25GEzmCgWXLNryknZcHQv8hpn8UBnhFKdvkxHVUwFnb5b3SyVWSF7K9xxtjLSqbjJMA3ub4VvVdrBnq",
        "6wjDCfDU6dS9AEoLWt6C3HP59cLrtJotLkbbFLojSGco1ZwqPJJF4maty25VvCpi9WSeYaFFNnjBvnmkZK3Wsvz",
        "7eWinWZemB5wqCXpDxxQ8Gu1QsLVpuaFUJHKuwf9qA8B84YeExRKt28GeiGV2Ps6VkWEibADZmWExv7ahqXEtEC",
        "PvUwSS3HJTSxXNP9QrcaQ2o916c1kQH68xNABiGr64nR69k1KuqtmdjNrGNSBbKaLkqGjcQpoWRNAKXP7BHe1Uc",
        "TBN6r6vV6aWr6tyFXTXDq8xwApj3ngqz8rzUpzG4LbXaKwXBc4pcEQSQdp768htPvmhWwMj345cZRNvpewHYPBs",
        "qhubHWFnAb62vWz5T52CeEKS1WpiAhcmRA1tCZqFgVbqnKSkSY5VhgZZAs6NQZioTDzH3BkNgddCDCcyimN24WQ"
      ],
      "type": "rare_overlap",
      "via": null,
      "via_checked": null,
      "words": "7por…TeaQ and 7ktZ…iKFh both traded 10 uncommon coins over 2 days (the rarest traded by 8 wallets)"
    },
    {
      "a": "Bswb3UyeD1pUTaGiE6WvqwFpJZsQSEY1xhJePCDTHdvp",
      "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
      "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
      "b": "C9cmcgqgaD1P1wGjyHpc1SLsHCiD8VHJCKyGciPrGyDe",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3EKkiwNLWqoUbzFkPrmKbtUB4EweE6f4STzevYUmezeL",
        "2xea9jWJ9eca3dFiefTeSPP85c6qXqunCqL2h2JNffMW",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2RJD1KnDRGEkvuFfAGrJ7PD28LRE9LRDjZznDywagzmr",
        "29d2S7vB453rNYFdR5Ycwt7y9haRT5fwVwL9zTmBhfV2",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC"
      ],
      "coins_count": 7,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "overlap",
      "found": null,
      "internal": true,
      "method": "overlap",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 0,
        "expected": 0.8,
        "p": 0.001116139550423445,
        "q": 0.006445705903695395,
        "same_slot": 0,
        "shared_coins": 7,
        "stratum": 0,
        "support": 7,
        "survives_any_coin": false
      },
      "strength": "weak",
      "tier": "behaviour",
      "txs": [
        "26vBhLjHL55Q1RLSYCg5Q4b7vdSuuZBcNFE77p39N3qwQ5GFGis8kEgVvj2EPm8yPZAdVfKGWo9MEffXjppS2cbz",
        "2L1BwG8vh93YE3JyiCMGP1jyWSWzqA39k1X9Ghh4jNjo2GCLvnYMrG14yRr4JdYAftbpUnudWDkFYwYdSSYRKLzy",
        "2epRyrhHvwQnuvfhSXGcvFE56EkMtBkWiiuCeiSocCcCwjjAouGAUDrkqnHLnvDm8SkKH1aZf1e37aQvmN2Vsfbm",
        "2uK8bT1vaYqFThW1huiWykKVy2T8XWHYmXdEPmCqbjJfDbWEo2y1rCrBpMhtBDHxmeyodwGd465nEEHQ4wCsDM8U",
        "3H5XM4tb6PiDP4462PHramh6ngbqP7a8Rr55mLZSYzwJ3CyK9n7GexKFQK6FRWtRWdUUsQcpiWcUGRTx66Vfcinh",
        "3kshKC3xLuzQgHDUHXqTEaNhqDKyiGm3p423i2A9MsdoiSdLVuBhAJQ6AyyFBesJgHRAubeurwagvF3NdWprwKws",
        "4UyksyxqLiGPNrSKcewuK7aGbocVecYmu3XYa3j8tH1EUi7SYSBPx874GVwDRQcAXiGgxE2wprvjY8DwZEJJHGhp",
        "4Y5ie9HwnAKxdrxz2iQBFuED8vcLuLqPG2PYz9N9Qo39L5DzY5a4SN5usV3KjH3ST33wdh7Xzzgu4deMWEv7yZQd",
        "51KF7CYM8LMgxdaXC4xQV2QS1hZpvSuyL1CYfQ36DZ4vFJNTFRb1oeM53WPReVgE6HVvaZ74RCRfC7kxaguJRHCH",
        "5unBiWgKCvHQZ859QCGxSebG2iDfxdmryzX6xHLYWsCd6NbQyUF4hYMoFkVbJRomyWmLiGWf2oNaCN7bFR3GTJWd",
        "5yDmDY1jHVNv9ebdzAU7v1S72UAgBW2zD4oQtjJL5VbCodqu1hx91fKvSngEcDozhxBRdUA4yLEVzFvvtZiarsyG",
        "M71sFo7deXfSYmMcG85xMRChNj2C9z7tbdQ3gCkJpmQuutzDgyKQ3jZKGDPzGrimzuqbWGy1GiuhJYKAW7FTZTT",
        "nx5cPm6L68o4ptUQh3aQ4H5bJh71Sr1CZ4DrZT9yCaKUTGLutg1YoLuUoufgUiyPhcGAih6HujuMGhWf6BvapGo",
        "qzMNXVcux8Qf6KCYF4jN4GvaZgiy5TkBPwn8VAyRqryN8zKT2NeYtqujXy5j17XFNmMdtVPxLTL5psskKgPH5Vp"
      ],
      "type": "rare_overlap",
      "via": null,
      "via_checked": null,
      "words": "Bswb…Hdvp and C9cm…GyDe both traded 7 uncommon coins over 2 days (the rarest traded by 6 wallets)"
    },
    {
      "a": "Bswb3UyeD1pUTaGiE6WvqwFpJZsQSEY1xhJePCDTHdvp",
      "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
      "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
      "b": "CRHxBthiwQCHaJGmiV8HAwRvFqZ1pk2aRxdtrEaFGJWU",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3EKkiwNLWqoUbzFkPrmKbtUB4EweE6f4STzevYUmezeL",
        "2xea9jWJ9eca3dFiefTeSPP85c6qXqunCqL2h2JNffMW",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2RJD1KnDRGEkvuFfAGrJ7PD28LRE9LRDjZznDywagzmr",
        "29d2S7vB453rNYFdR5Ycwt7y9haRT5fwVwL9zTmBhfV2",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC"
      ],
      "coins_count": 7,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "overlap",
      "found": null,
      "internal": true,
      "method": "overlap",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 0,
        "expected": 0.8,
        "p": 0.001116139550423445,
        "q": 0.006445705903695395,
        "same_slot": 0,
        "shared_coins": 7,
        "stratum": 0,
        "support": 7,
        "survives_any_coin": false
      },
      "strength": "weak",
      "tier": "behaviour",
      "txs": [
        "27kEs6SUozaUCqAUFSZ7xFWKE5kbef7AofNUdDhSVQdkqnqXpPX5ajXyEHH72UtrXLVMbsaAeF6mvRZzJXi4dHAQ",
        "2epRyrhHvwQnuvfhSXGcvFE56EkMtBkWiiuCeiSocCcCwjjAouGAUDrkqnHLnvDm8SkKH1aZf1e37aQvmN2Vsfbm",
        "3H5XM4tb6PiDP4462PHramh6ngbqP7a8Rr55mLZSYzwJ3CyK9n7GexKFQK6FRWtRWdUUsQcpiWcUGRTx66Vfcinh",
        "4R7ijZLpTdzENHhwK4jgZWyTXG7XZM3vHiH2UsP92czxAVjGaRV7jB4XxUXUeewWJwpEZpVqHESx65K3iyJzUZhp",
        "4UyksyxqLiGPNrSKcewuK7aGbocVecYmu3XYa3j8tH1EUi7SYSBPx874GVwDRQcAXiGgxE2wprvjY8DwZEJJHGhp",
        "4Y5ie9HwnAKxdrxz2iQBFuED8vcLuLqPG2PYz9N9Qo39L5DzY5a4SN5usV3KjH3ST33wdh7Xzzgu4deMWEv7yZQd",
        "51KF7CYM8LMgxdaXC4xQV2QS1hZpvSuyL1CYfQ36DZ4vFJNTFRb1oeM53WPReVgE6HVvaZ74RCRfC7kxaguJRHCH",
        "54ZPzCLDtEQwf5ErVBSMWv8Yvy5cxvTeaExH1UDs5mBh9kuAZ9GKNs9Yij5kpwj4kDEuDkzSwJFnoipqPEuhZPAr",
        "5qxLLPishBFabxdSrxCXtE6biwVcz3LfkSKhP831xV5jWeE3tLd6G1han7onfXi7QSZJ9Df3S2bquiZGfTDQxRYi",
        "5unBiWgKCvHQZ859QCGxSebG2iDfxdmryzX6xHLYWsCd6NbQyUF4hYMoFkVbJRomyWmLiGWf2oNaCN7bFR3GTJWd",
        "VF9arA34zQ4PhUTGTXYrtaqjfarCLocytbrZSir3kVB1sgz3vaavNXJsswSq3ktEfqjvx42JeH7iNmHgtgdQ7xL",
        "beNoHhN8GqS2iCH3q2v3tUEeR4yWrvscP97eR3u8Vv32i5QU51N3QJN3aaRuKQDXm4LrsTsu4uzb8EVkRZs7R2M",
        "mPWgVAsrrp3F49k61ZAfPE3Mj3LMZvzZyg2Sm2Xv7yP6z32mAWmSxcHNa3b5xsbeyH2BGEDgY9Ce43iWZC1eYsP",
        "qzMNXVcux8Qf6KCYF4jN4GvaZgiy5TkBPwn8VAyRqryN8zKT2NeYtqujXy5j17XFNmMdtVPxLTL5psskKgPH5Vp"
      ],
      "type": "rare_overlap",
      "via": null,
      "via_checked": null,
      "words": "Bswb…Hdvp and CRHx…GJWU both traded 7 uncommon coins over 2 days (the rarest traded by 6 wallets)"
    },
    {
      "a": "Bswb3UyeD1pUTaGiE6WvqwFpJZsQSEY1xhJePCDTHdvp",
      "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
      "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
      "b": "Cgy8m6ZmJbPC8fGoTgRxLSWyEUPpWzmrfbJX5kkeFdoJ",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3EKkiwNLWqoUbzFkPrmKbtUB4EweE6f4STzevYUmezeL",
        "2xea9jWJ9eca3dFiefTeSPP85c6qXqunCqL2h2JNffMW",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2RJD1KnDRGEkvuFfAGrJ7PD28LRE9LRDjZznDywagzmr",
        "29d2S7vB453rNYFdR5Ycwt7y9haRT5fwVwL9zTmBhfV2",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC"
      ],
      "coins_count": 7,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "overlap",
      "found": null,
      "internal": true,
      "method": "overlap",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 0,
        "expected": 0.8,
        "p": 0.001116139550423445,
        "q": 0.006445705903695395,
        "same_slot": 0,
        "shared_coins": 7,
        "stratum": 0,
        "support": 7,
        "survives_any_coin": false
      },
      "strength": "weak",
      "tier": "behaviour",
      "txs": [
        "29tWRaXoeSosBQd2ixTaDJBgcXDbT2KJiXMazdzJbJMJ7LDX6MbpDyM1EgRsTSc48hHDVfKtxFxi5vqvoPSEvp6m",
        "2epRyrhHvwQnuvfhSXGcvFE56EkMtBkWiiuCeiSocCcCwjjAouGAUDrkqnHLnvDm8SkKH1aZf1e37aQvmN2Vsfbm",
        "2kASY3mBSxAfMv9Sqxm6Mu74AePZyY2S8RfY7m5Z4bMudjzr7FkBk9yoG6EupeJwQiwoyNyPnnoTey2Px6ysMXp6",
        "3A4Yhoy5nMiNKZ7zBku5PF5Nt1PWrL35bt82Ux66cGWXkUEBPEnLefMQbe3uVAYRqChkTCwn9AC1dXdbPEvx8Mba",
        "3H5XM4tb6PiDP4462PHramh6ngbqP7a8Rr55mLZSYzwJ3CyK9n7GexKFQK6FRWtRWdUUsQcpiWcUGRTx66Vfcinh",
        "3cHCtVTgLCzmq6JRmDHkRwVbipZTXqbRUDvD9xtJt8cZyFwytR4g9PdTHjpDCnre5ScCkVupK5btSSkjhh6fh2FT",
        "4UyksyxqLiGPNrSKcewuK7aGbocVecYmu3XYa3j8tH1EUi7SYSBPx874GVwDRQcAXiGgxE2wprvjY8DwZEJJHGhp",
        "4Y5ie9HwnAKxdrxz2iQBFuED8vcLuLqPG2PYz9N9Qo39L5DzY5a4SN5usV3KjH3ST33wdh7Xzzgu4deMWEv7yZQd",
        "51KF7CYM8LMgxdaXC4xQV2QS1hZpvSuyL1CYfQ36DZ4vFJNTFRb1oeM53WPReVgE6HVvaZ74RCRfC7kxaguJRHCH",
        "5nkqN6rSDFqggHH63G6riKjDGEzngiqhgzU1zaRBMSAY4v8mkwyDoFRgZTaA6fkdEfvbkd5nSGcjSJqcVVYyCnzx",
        "5qaQHWRNYCKf5kq9UKpaawkFtFzAkmdSCB7cqoxtUeHPJFxDECmKiuD6kqtB4UxeTGirhWoBEgNjJTua5GYoFcfG",
        "5unBiWgKCvHQZ859QCGxSebG2iDfxdmryzX6xHLYWsCd6NbQyUF4hYMoFkVbJRomyWmLiGWf2oNaCN7bFR3GTJWd",
        "LwEefUGzGKDWoyKGPYFQWL3jkyHkuLUZxN2wYN4fftZPcTkaV7ibm8znXFw1qa2nu9r2Mz1eSg8v1ceD8DrXwE1",
        "qzMNXVcux8Qf6KCYF4jN4GvaZgiy5TkBPwn8VAyRqryN8zKT2NeYtqujXy5j17XFNmMdtVPxLTL5psskKgPH5Vp"
      ],
      "type": "rare_overlap",
      "via": null,
      "via_checked": null,
      "words": "Bswb…Hdvp and Cgy8…FdoJ both traded 7 uncommon coins over 2 days (the rarest traded by 6 wallets)"
    },
    {
      "a": "Bswb3UyeD1pUTaGiE6WvqwFpJZsQSEY1xhJePCDTHdvp",
      "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
      "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
      "b": "CxeKLJRofna6h2GqCsjdVwc2D7EdDFX8uDy9KGw3Ey68",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3EKkiwNLWqoUbzFkPrmKbtUB4EweE6f4STzevYUmezeL",
        "2xea9jWJ9eca3dFiefTeSPP85c6qXqunCqL2h2JNffMW",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2RJD1KnDRGEkvuFfAGrJ7PD28LRE9LRDjZznDywagzmr",
        "29d2S7vB453rNYFdR5Ycwt7y9haRT5fwVwL9zTmBhfV2",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC"
      ],
      "coins_count": 7,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "overlap",
      "found": null,
      "internal": true,
      "method": "overlap",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 0,
        "expected": 0.8,
        "p": 0.001116139550423445,
        "q": 0.006445705903695395,
        "same_slot": 0,
        "shared_coins": 7,
        "stratum": 0,
        "support": 7,
        "survives_any_coin": false
      },
      "strength": "weak",
      "tier": "behaviour",
      "txs": [
        "21T9mhkEjWh76XqY1Rk6oaC7q59tb5C6Dbw9YFtKFGRJ7p86HfFMPgYs99MsWm4fQXgVc6dG9TXNwE9m7PDHnc9t",
        "2epRyrhHvwQnuvfhSXGcvFE56EkMtBkWiiuCeiSocCcCwjjAouGAUDrkqnHLnvDm8SkKH1aZf1e37aQvmN2Vsfbm",
        "3H5XM4tb6PiDP4462PHramh6ngbqP7a8Rr55mLZSYzwJ3CyK9n7GexKFQK6FRWtRWdUUsQcpiWcUGRTx66Vfcinh",
        "3SuwV3uLrP8ThJK2E3QCHE5AicTRGxN4MYFaPEHcRgnyzoM3ZRVjTGDQUdFd3GQfxocRKZTkPE3S8XjqZBNLb3f3",
        "4UyksyxqLiGPNrSKcewuK7aGbocVecYmu3XYa3j8tH1EUi7SYSBPx874GVwDRQcAXiGgxE2wprvjY8DwZEJJHGhp",
        "4XFuG1LaEw14RmJdpSU8gaZUyHnJurwYc6j78r2k9Vw2RYFoR87m7VqTV4Ddh4XwvDctwc9XebSJjJSTbS8Wpwf5",
        "4Y5ie9HwnAKxdrxz2iQBFuED8vcLuLqPG2PYz9N9Qo39L5DzY5a4SN5usV3KjH3ST33wdh7Xzzgu4deMWEv7yZQd",
        "4fZA9quGk9Z3NtT8b7fnQ7UVyKpKse51cJUiLLVyonNw4R2G7iobKu5A5VmNLoyXz8BKcUmcGdigVKxJHq94sjC6",
        "4srzeHKR1SovAjyN2KQUyqSstB93NYKUVKj9o98wQwHhpwcquWcppuBG8CPRZhmucjEBS1jSwj3d4tXfHSzBNDqK",
        "51KF7CYM8LMgxdaXC4xQV2QS1hZpvSuyL1CYfQ36DZ4vFJNTFRb1oeM53WPReVgE6HVvaZ74RCRfC7kxaguJRHCH",
        "5g7t9Sup7LHadPKVfRWwxzUpaf63JHC8PSzKd5wjHueFnNeoWeHeM98jkL4cga92QB8Zk7sQ213VY3sq9fdjW49F",
        "5unBiWgKCvHQZ859QCGxSebG2iDfxdmryzX6xHLYWsCd6NbQyUF4hYMoFkVbJRomyWmLiGWf2oNaCN7bFR3GTJWd",
        "Ct2XeT6X4oa35UmvRrfJ2eDE5NagR72CJ6SqGn1EaRGfEsJjshJyoqHdYBg3hkp1b59C5t3VCiofQXdXWZvLCok",
        "qzMNXVcux8Qf6KCYF4jN4GvaZgiy5TkBPwn8VAyRqryN8zKT2NeYtqujXy5j17XFNmMdtVPxLTL5psskKgPH5Vp"
      ],
      "type": "rare_overlap",
      "via": null,
      "via_checked": null,
      "words": "CxeK…Ey68 and Bswb…Hdvp both traded 7 uncommon coins over 2 days (the rarest traded by 6 wallets)"
    },
    {
      "a": "C9cmcgqgaD1P1wGjyHpc1SLsHCiD8VHJCKyGciPrGyDe",
      "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
      "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
      "b": "CRHxBthiwQCHaJGmiV8HAwRvFqZ1pk2aRxdtrEaFGJWU",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3EKkiwNLWqoUbzFkPrmKbtUB4EweE6f4STzevYUmezeL",
        "2xea9jWJ9eca3dFiefTeSPP85c6qXqunCqL2h2JNffMW",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2RJD1KnDRGEkvuFfAGrJ7PD28LRE9LRDjZznDywagzmr",
        "29d2S7vB453rNYFdR5Ycwt7y9haRT5fwVwL9zTmBhfV2",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC"
      ],
      "coins_count": 7,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "overlap",
      "found": null,
      "internal": true,
      "method": "overlap",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 0,
        "expected": 0.8,
        "p": 0.001116139550423445,
        "q": 0.006445705903695395,
        "same_slot": 0,
        "shared_coins": 7,
        "stratum": 0,
        "support": 7,
        "survives_any_coin": false
      },
      "strength": "weak",
      "tier": "behaviour",
      "txs": [
        "26vBhLjHL55Q1RLSYCg5Q4b7vdSuuZBcNFE77p39N3qwQ5GFGis8kEgVvj2EPm8yPZAdVfKGWo9MEffXjppS2cbz",
        "27kEs6SUozaUCqAUFSZ7xFWKE5kbef7AofNUdDhSVQdkqnqXpPX5ajXyEHH72UtrXLVMbsaAeF6mvRZzJXi4dHAQ",
        "2L1BwG8vh93YE3JyiCMGP1jyWSWzqA39k1X9Ghh4jNjo2GCLvnYMrG14yRr4JdYAftbpUnudWDkFYwYdSSYRKLzy",
        "2uK8bT1vaYqFThW1huiWykKVy2T8XWHYmXdEPmCqbjJfDbWEo2y1rCrBpMhtBDHxmeyodwGd465nEEHQ4wCsDM8U",
        "3kshKC3xLuzQgHDUHXqTEaNhqDKyiGm3p423i2A9MsdoiSdLVuBhAJQ6AyyFBesJgHRAubeurwagvF3NdWprwKws",
        "4R7ijZLpTdzENHhwK4jgZWyTXG7XZM3vHiH2UsP92czxAVjGaRV7jB4XxUXUeewWJwpEZpVqHESx65K3iyJzUZhp",
        "54ZPzCLDtEQwf5ErVBSMWv8Yvy5cxvTeaExH1UDs5mBh9kuAZ9GKNs9Yij5kpwj4kDEuDkzSwJFnoipqPEuhZPAr",
        "5qxLLPishBFabxdSrxCXtE6biwVcz3LfkSKhP831xV5jWeE3tLd6G1han7onfXi7QSZJ9Df3S2bquiZGfTDQxRYi",
        "5yDmDY1jHVNv9ebdzAU7v1S72UAgBW2zD4oQtjJL5VbCodqu1hx91fKvSngEcDozhxBRdUA4yLEVzFvvtZiarsyG",
        "M71sFo7deXfSYmMcG85xMRChNj2C9z7tbdQ3gCkJpmQuutzDgyKQ3jZKGDPzGrimzuqbWGy1GiuhJYKAW7FTZTT",
        "VF9arA34zQ4PhUTGTXYrtaqjfarCLocytbrZSir3kVB1sgz3vaavNXJsswSq3ktEfqjvx42JeH7iNmHgtgdQ7xL",
        "beNoHhN8GqS2iCH3q2v3tUEeR4yWrvscP97eR3u8Vv32i5QU51N3QJN3aaRuKQDXm4LrsTsu4uzb8EVkRZs7R2M",
        "mPWgVAsrrp3F49k61ZAfPE3Mj3LMZvzZyg2Sm2Xv7yP6z32mAWmSxcHNa3b5xsbeyH2BGEDgY9Ce43iWZC1eYsP",
        "nx5cPm6L68o4ptUQh3aQ4H5bJh71Sr1CZ4DrZT9yCaKUTGLutg1YoLuUoufgUiyPhcGAih6HujuMGhWf6BvapGo"
      ],
      "type": "rare_overlap",
      "via": null,
      "via_checked": null,
      "words": "C9cm…GyDe and CRHx…GJWU both traded 7 uncommon coins over 2 days (the rarest traded by 6 wallets)"
    },
    {
      "a": "C9cmcgqgaD1P1wGjyHpc1SLsHCiD8VHJCKyGciPrGyDe",
      "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
      "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
      "b": "Cgy8m6ZmJbPC8fGoTgRxLSWyEUPpWzmrfbJX5kkeFdoJ",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3EKkiwNLWqoUbzFkPrmKbtUB4EweE6f4STzevYUmezeL",
        "2xea9jWJ9eca3dFiefTeSPP85c6qXqunCqL2h2JNffMW",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2RJD1KnDRGEkvuFfAGrJ7PD28LRE9LRDjZznDywagzmr",
        "29d2S7vB453rNYFdR5Ycwt7y9haRT5fwVwL9zTmBhfV2",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC"
      ],
      "coins_count": 7,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "overlap",
      "found": null,
      "internal": true,
      "method": "overlap",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 0,
        "expected": 0.8,
        "p": 0.001116139550423445,
        "q": 0.006445705903695395,
        "same_slot": 0,
        "shared_coins": 7,
        "stratum": 0,
        "support": 7,
        "survives_any_coin": false
      },
      "strength": "weak",
      "tier": "behaviour",
      "txs": [
        "26vBhLjHL55Q1RLSYCg5Q4b7vdSuuZBcNFE77p39N3qwQ5GFGis8kEgVvj2EPm8yPZAdVfKGWo9MEffXjppS2cbz",
        "29tWRaXoeSosBQd2ixTaDJBgcXDbT2KJiXMazdzJbJMJ7LDX6MbpDyM1EgRsTSc48hHDVfKtxFxi5vqvoPSEvp6m",
        "2L1BwG8vh93YE3JyiCMGP1jyWSWzqA39k1X9Ghh4jNjo2GCLvnYMrG14yRr4JdYAftbpUnudWDkFYwYdSSYRKLzy",
        "2kASY3mBSxAfMv9Sqxm6Mu74AePZyY2S8RfY7m5Z4bMudjzr7FkBk9yoG6EupeJwQiwoyNyPnnoTey2Px6ysMXp6",
        "2uK8bT1vaYqFThW1huiWykKVy2T8XWHYmXdEPmCqbjJfDbWEo2y1rCrBpMhtBDHxmeyodwGd465nEEHQ4wCsDM8U",
        "3A4Yhoy5nMiNKZ7zBku5PF5Nt1PWrL35bt82Ux66cGWXkUEBPEnLefMQbe3uVAYRqChkTCwn9AC1dXdbPEvx8Mba",
        "3cHCtVTgLCzmq6JRmDHkRwVbipZTXqbRUDvD9xtJt8cZyFwytR4g9PdTHjpDCnre5ScCkVupK5btSSkjhh6fh2FT",
        "3kshKC3xLuzQgHDUHXqTEaNhqDKyiGm3p423i2A9MsdoiSdLVuBhAJQ6AyyFBesJgHRAubeurwagvF3NdWprwKws",
        "5nkqN6rSDFqggHH63G6riKjDGEzngiqhgzU1zaRBMSAY4v8mkwyDoFRgZTaA6fkdEfvbkd5nSGcjSJqcVVYyCnzx",
        "5qaQHWRNYCKf5kq9UKpaawkFtFzAkmdSCB7cqoxtUeHPJFxDECmKiuD6kqtB4UxeTGirhWoBEgNjJTua5GYoFcfG",
        "5yDmDY1jHVNv9ebdzAU7v1S72UAgBW2zD4oQtjJL5VbCodqu1hx91fKvSngEcDozhxBRdUA4yLEVzFvvtZiarsyG",
        "LwEefUGzGKDWoyKGPYFQWL3jkyHkuLUZxN2wYN4fftZPcTkaV7ibm8znXFw1qa2nu9r2Mz1eSg8v1ceD8DrXwE1",
        "M71sFo7deXfSYmMcG85xMRChNj2C9z7tbdQ3gCkJpmQuutzDgyKQ3jZKGDPzGrimzuqbWGy1GiuhJYKAW7FTZTT",
        "nx5cPm6L68o4ptUQh3aQ4H5bJh71Sr1CZ4DrZT9yCaKUTGLutg1YoLuUoufgUiyPhcGAih6HujuMGhWf6BvapGo"
      ],
      "type": "rare_overlap",
      "via": null,
      "via_checked": null,
      "words": "C9cm…GyDe and Cgy8…FdoJ both traded 7 uncommon coins over 2 days (the rarest traded by 6 wallets)"
    },
    {
      "a": "C9cmcgqgaD1P1wGjyHpc1SLsHCiD8VHJCKyGciPrGyDe",
      "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
      "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
      "b": "CxeKLJRofna6h2GqCsjdVwc2D7EdDFX8uDy9KGw3Ey68",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3EKkiwNLWqoUbzFkPrmKbtUB4EweE6f4STzevYUmezeL",
        "2xea9jWJ9eca3dFiefTeSPP85c6qXqunCqL2h2JNffMW",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2RJD1KnDRGEkvuFfAGrJ7PD28LRE9LRDjZznDywagzmr",
        "29d2S7vB453rNYFdR5Ycwt7y9haRT5fwVwL9zTmBhfV2",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC"
      ],
      "coins_count": 7,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "overlap",
      "found": null,
      "internal": true,
      "method": "overlap",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 0,
        "expected": 0.8,
        "p": 0.001116139550423445,
        "q": 0.006445705903695395,
        "same_slot": 0,
        "shared_coins": 7,
        "stratum": 0,
        "support": 7,
        "survives_any_coin": false
      },
      "strength": "weak",
      "tier": "behaviour",
      "txs": [
        "21T9mhkEjWh76XqY1Rk6oaC7q59tb5C6Dbw9YFtKFGRJ7p86HfFMPgYs99MsWm4fQXgVc6dG9TXNwE9m7PDHnc9t",
        "26vBhLjHL55Q1RLSYCg5Q4b7vdSuuZBcNFE77p39N3qwQ5GFGis8kEgVvj2EPm8yPZAdVfKGWo9MEffXjppS2cbz",
        "2L1BwG8vh93YE3JyiCMGP1jyWSWzqA39k1X9Ghh4jNjo2GCLvnYMrG14yRr4JdYAftbpUnudWDkFYwYdSSYRKLzy",
        "2uK8bT1vaYqFThW1huiWykKVy2T8XWHYmXdEPmCqbjJfDbWEo2y1rCrBpMhtBDHxmeyodwGd465nEEHQ4wCsDM8U",
        "3SuwV3uLrP8ThJK2E3QCHE5AicTRGxN4MYFaPEHcRgnyzoM3ZRVjTGDQUdFd3GQfxocRKZTkPE3S8XjqZBNLb3f3",
        "3kshKC3xLuzQgHDUHXqTEaNhqDKyiGm3p423i2A9MsdoiSdLVuBhAJQ6AyyFBesJgHRAubeurwagvF3NdWprwKws",
        "4XFuG1LaEw14RmJdpSU8gaZUyHnJurwYc6j78r2k9Vw2RYFoR87m7VqTV4Ddh4XwvDctwc9XebSJjJSTbS8Wpwf5",
        "4fZA9quGk9Z3NtT8b7fnQ7UVyKpKse51cJUiLLVyonNw4R2G7iobKu5A5VmNLoyXz8BKcUmcGdigVKxJHq94sjC6",
        "4srzeHKR1SovAjyN2KQUyqSstB93NYKUVKj9o98wQwHhpwcquWcppuBG8CPRZhmucjEBS1jSwj3d4tXfHSzBNDqK",
        "5g7t9Sup7LHadPKVfRWwxzUpaf63JHC8PSzKd5wjHueFnNeoWeHeM98jkL4cga92QB8Zk7sQ213VY3sq9fdjW49F",
        "5yDmDY1jHVNv9ebdzAU7v1S72UAgBW2zD4oQtjJL5VbCodqu1hx91fKvSngEcDozhxBRdUA4yLEVzFvvtZiarsyG",
        "Ct2XeT6X4oa35UmvRrfJ2eDE5NagR72CJ6SqGn1EaRGfEsJjshJyoqHdYBg3hkp1b59C5t3VCiofQXdXWZvLCok",
        "M71sFo7deXfSYmMcG85xMRChNj2C9z7tbdQ3gCkJpmQuutzDgyKQ3jZKGDPzGrimzuqbWGy1GiuhJYKAW7FTZTT",
        "nx5cPm6L68o4ptUQh3aQ4H5bJh71Sr1CZ4DrZT9yCaKUTGLutg1YoLuUoufgUiyPhcGAih6HujuMGhWf6BvapGo"
      ],
      "type": "rare_overlap",
      "via": null,
      "via_checked": null,
      "words": "CxeK…Ey68 and C9cm…GyDe both traded 7 uncommon coins over 2 days (the rarest traded by 6 wallets)"
    },
    {
      "a": "CRHxBthiwQCHaJGmiV8HAwRvFqZ1pk2aRxdtrEaFGJWU",
      "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
      "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
      "b": "Cgy8m6ZmJbPC8fGoTgRxLSWyEUPpWzmrfbJX5kkeFdoJ",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3EKkiwNLWqoUbzFkPrmKbtUB4EweE6f4STzevYUmezeL",
        "2xea9jWJ9eca3dFiefTeSPP85c6qXqunCqL2h2JNffMW",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2RJD1KnDRGEkvuFfAGrJ7PD28LRE9LRDjZznDywagzmr",
        "29d2S7vB453rNYFdR5Ycwt7y9haRT5fwVwL9zTmBhfV2",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC"
      ],
      "coins_count": 7,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "overlap",
      "found": null,
      "internal": true,
      "method": "overlap",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 0,
        "expected": 0.8,
        "p": 0.001116139550423445,
        "q": 0.006445705903695395,
        "same_slot": 0,
        "shared_coins": 7,
        "stratum": 0,
        "support": 7,
        "survives_any_coin": false
      },
      "strength": "weak",
      "tier": "behaviour",
      "txs": [
        "27kEs6SUozaUCqAUFSZ7xFWKE5kbef7AofNUdDhSVQdkqnqXpPX5ajXyEHH72UtrXLVMbsaAeF6mvRZzJXi4dHAQ",
        "29tWRaXoeSosBQd2ixTaDJBgcXDbT2KJiXMazdzJbJMJ7LDX6MbpDyM1EgRsTSc48hHDVfKtxFxi5vqvoPSEvp6m",
        "2kASY3mBSxAfMv9Sqxm6Mu74AePZyY2S8RfY7m5Z4bMudjzr7FkBk9yoG6EupeJwQiwoyNyPnnoTey2Px6ysMXp6",
        "3A4Yhoy5nMiNKZ7zBku5PF5Nt1PWrL35bt82Ux66cGWXkUEBPEnLefMQbe3uVAYRqChkTCwn9AC1dXdbPEvx8Mba",
        "3cHCtVTgLCzmq6JRmDHkRwVbipZTXqbRUDvD9xtJt8cZyFwytR4g9PdTHjpDCnre5ScCkVupK5btSSkjhh6fh2FT",
        "4R7ijZLpTdzENHhwK4jgZWyTXG7XZM3vHiH2UsP92czxAVjGaRV7jB4XxUXUeewWJwpEZpVqHESx65K3iyJzUZhp",
        "54ZPzCLDtEQwf5ErVBSMWv8Yvy5cxvTeaExH1UDs5mBh9kuAZ9GKNs9Yij5kpwj4kDEuDkzSwJFnoipqPEuhZPAr",
        "5nkqN6rSDFqggHH63G6riKjDGEzngiqhgzU1zaRBMSAY4v8mkwyDoFRgZTaA6fkdEfvbkd5nSGcjSJqcVVYyCnzx",
        "5qaQHWRNYCKf5kq9UKpaawkFtFzAkmdSCB7cqoxtUeHPJFxDECmKiuD6kqtB4UxeTGirhWoBEgNjJTua5GYoFcfG",
        "5qxLLPishBFabxdSrxCXtE6biwVcz3LfkSKhP831xV5jWeE3tLd6G1han7onfXi7QSZJ9Df3S2bquiZGfTDQxRYi",
        "LwEefUGzGKDWoyKGPYFQWL3jkyHkuLUZxN2wYN4fftZPcTkaV7ibm8znXFw1qa2nu9r2Mz1eSg8v1ceD8DrXwE1",
        "VF9arA34zQ4PhUTGTXYrtaqjfarCLocytbrZSir3kVB1sgz3vaavNXJsswSq3ktEfqjvx42JeH7iNmHgtgdQ7xL",
        "beNoHhN8GqS2iCH3q2v3tUEeR4yWrvscP97eR3u8Vv32i5QU51N3QJN3aaRuKQDXm4LrsTsu4uzb8EVkRZs7R2M",
        "mPWgVAsrrp3F49k61ZAfPE3Mj3LMZvzZyg2Sm2Xv7yP6z32mAWmSxcHNa3b5xsbeyH2BGEDgY9Ce43iWZC1eYsP"
      ],
      "type": "rare_overlap",
      "via": null,
      "via_checked": null,
      "words": "CRHx…GJWU and Cgy8…FdoJ both traded 7 uncommon coins over 2 days (the rarest traded by 6 wallets)"
    },
    {
      "a": "CRHxBthiwQCHaJGmiV8HAwRvFqZ1pk2aRxdtrEaFGJWU",
      "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
      "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
      "b": "CxeKLJRofna6h2GqCsjdVwc2D7EdDFX8uDy9KGw3Ey68",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3EKkiwNLWqoUbzFkPrmKbtUB4EweE6f4STzevYUmezeL",
        "2xea9jWJ9eca3dFiefTeSPP85c6qXqunCqL2h2JNffMW",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2RJD1KnDRGEkvuFfAGrJ7PD28LRE9LRDjZznDywagzmr",
        "29d2S7vB453rNYFdR5Ycwt7y9haRT5fwVwL9zTmBhfV2",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC"
      ],
      "coins_count": 7,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "overlap",
      "found": null,
      "internal": true,
      "method": "overlap",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 0,
        "expected": 0.8,
        "p": 0.001116139550423445,
        "q": 0.006445705903695395,
        "same_slot": 0,
        "shared_coins": 7,
        "stratum": 0,
        "support": 7,
        "survives_any_coin": false
      },
      "strength": "weak",
      "tier": "behaviour",
      "txs": [
        "21T9mhkEjWh76XqY1Rk6oaC7q59tb5C6Dbw9YFtKFGRJ7p86HfFMPgYs99MsWm4fQXgVc6dG9TXNwE9m7PDHnc9t",
        "27kEs6SUozaUCqAUFSZ7xFWKE5kbef7AofNUdDhSVQdkqnqXpPX5ajXyEHH72UtrXLVMbsaAeF6mvRZzJXi4dHAQ",
        "3SuwV3uLrP8ThJK2E3QCHE5AicTRGxN4MYFaPEHcRgnyzoM3ZRVjTGDQUdFd3GQfxocRKZTkPE3S8XjqZBNLb3f3",
        "4R7ijZLpTdzENHhwK4jgZWyTXG7XZM3vHiH2UsP92czxAVjGaRV7jB4XxUXUeewWJwpEZpVqHESx65K3iyJzUZhp",
        "4XFuG1LaEw14RmJdpSU8gaZUyHnJurwYc6j78r2k9Vw2RYFoR87m7VqTV4Ddh4XwvDctwc9XebSJjJSTbS8Wpwf5",
        "4fZA9quGk9Z3NtT8b7fnQ7UVyKpKse51cJUiLLVyonNw4R2G7iobKu5A5VmNLoyXz8BKcUmcGdigVKxJHq94sjC6",
        "4srzeHKR1SovAjyN2KQUyqSstB93NYKUVKj9o98wQwHhpwcquWcppuBG8CPRZhmucjEBS1jSwj3d4tXfHSzBNDqK",
        "54ZPzCLDtEQwf5ErVBSMWv8Yvy5cxvTeaExH1UDs5mBh9kuAZ9GKNs9Yij5kpwj4kDEuDkzSwJFnoipqPEuhZPAr",
        "5g7t9Sup7LHadPKVfRWwxzUpaf63JHC8PSzKd5wjHueFnNeoWeHeM98jkL4cga92QB8Zk7sQ213VY3sq9fdjW49F",
        "5qxLLPishBFabxdSrxCXtE6biwVcz3LfkSKhP831xV5jWeE3tLd6G1han7onfXi7QSZJ9Df3S2bquiZGfTDQxRYi",
        "Ct2XeT6X4oa35UmvRrfJ2eDE5NagR72CJ6SqGn1EaRGfEsJjshJyoqHdYBg3hkp1b59C5t3VCiofQXdXWZvLCok",
        "VF9arA34zQ4PhUTGTXYrtaqjfarCLocytbrZSir3kVB1sgz3vaavNXJsswSq3ktEfqjvx42JeH7iNmHgtgdQ7xL",
        "beNoHhN8GqS2iCH3q2v3tUEeR4yWrvscP97eR3u8Vv32i5QU51N3QJN3aaRuKQDXm4LrsTsu4uzb8EVkRZs7R2M",
        "mPWgVAsrrp3F49k61ZAfPE3Mj3LMZvzZyg2Sm2Xv7yP6z32mAWmSxcHNa3b5xsbeyH2BGEDgY9Ce43iWZC1eYsP"
      ],
      "type": "rare_overlap",
      "via": null,
      "via_checked": null,
      "words": "CxeK…Ey68 and CRHx…GJWU both traded 7 uncommon coins over 2 days (the rarest traded by 6 wallets)"
    },
    {
      "a": "Cgy8m6ZmJbPC8fGoTgRxLSWyEUPpWzmrfbJX5kkeFdoJ",
      "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
      "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
      "b": "CxeKLJRofna6h2GqCsjdVwc2D7EdDFX8uDy9KGw3Ey68",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3EKkiwNLWqoUbzFkPrmKbtUB4EweE6f4STzevYUmezeL",
        "2xea9jWJ9eca3dFiefTeSPP85c6qXqunCqL2h2JNffMW",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2RJD1KnDRGEkvuFfAGrJ7PD28LRE9LRDjZznDywagzmr",
        "29d2S7vB453rNYFdR5Ycwt7y9haRT5fwVwL9zTmBhfV2",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC"
      ],
      "coins_count": 7,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "overlap",
      "found": null,
      "internal": true,
      "method": "overlap",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 0,
        "expected": 0.8,
        "p": 0.001116139550423445,
        "q": 0.006445705903695395,
        "same_slot": 0,
        "shared_coins": 7,
        "stratum": 0,
        "support": 7,
        "survives_any_coin": false
      },
      "strength": "weak",
      "tier": "behaviour",
      "txs": [
        "21T9mhkEjWh76XqY1Rk6oaC7q59tb5C6Dbw9YFtKFGRJ7p86HfFMPgYs99MsWm4fQXgVc6dG9TXNwE9m7PDHnc9t",
        "29tWRaXoeSosBQd2ixTaDJBgcXDbT2KJiXMazdzJbJMJ7LDX6MbpDyM1EgRsTSc48hHDVfKtxFxi5vqvoPSEvp6m",
        "2kASY3mBSxAfMv9Sqxm6Mu74AePZyY2S8RfY7m5Z4bMudjzr7FkBk9yoG6EupeJwQiwoyNyPnnoTey2Px6ysMXp6",
        "3A4Yhoy5nMiNKZ7zBku5PF5Nt1PWrL35bt82Ux66cGWXkUEBPEnLefMQbe3uVAYRqChkTCwn9AC1dXdbPEvx8Mba",
        "3SuwV3uLrP8ThJK2E3QCHE5AicTRGxN4MYFaPEHcRgnyzoM3ZRVjTGDQUdFd3GQfxocRKZTkPE3S8XjqZBNLb3f3",
        "3cHCtVTgLCzmq6JRmDHkRwVbipZTXqbRUDvD9xtJt8cZyFwytR4g9PdTHjpDCnre5ScCkVupK5btSSkjhh6fh2FT",
        "4XFuG1LaEw14RmJdpSU8gaZUyHnJurwYc6j78r2k9Vw2RYFoR87m7VqTV4Ddh4XwvDctwc9XebSJjJSTbS8Wpwf5",
        "4fZA9quGk9Z3NtT8b7fnQ7UVyKpKse51cJUiLLVyonNw4R2G7iobKu5A5VmNLoyXz8BKcUmcGdigVKxJHq94sjC6",
        "4srzeHKR1SovAjyN2KQUyqSstB93NYKUVKj9o98wQwHhpwcquWcppuBG8CPRZhmucjEBS1jSwj3d4tXfHSzBNDqK",
        "5g7t9Sup7LHadPKVfRWwxzUpaf63JHC8PSzKd5wjHueFnNeoWeHeM98jkL4cga92QB8Zk7sQ213VY3sq9fdjW49F",
        "5nkqN6rSDFqggHH63G6riKjDGEzngiqhgzU1zaRBMSAY4v8mkwyDoFRgZTaA6fkdEfvbkd5nSGcjSJqcVVYyCnzx",
        "5qaQHWRNYCKf5kq9UKpaawkFtFzAkmdSCB7cqoxtUeHPJFxDECmKiuD6kqtB4UxeTGirhWoBEgNjJTua5GYoFcfG",
        "Ct2XeT6X4oa35UmvRrfJ2eDE5NagR72CJ6SqGn1EaRGfEsJjshJyoqHdYBg3hkp1b59C5t3VCiofQXdXWZvLCok",
        "LwEefUGzGKDWoyKGPYFQWL3jkyHkuLUZxN2wYN4fftZPcTkaV7ibm8znXFw1qa2nu9r2Mz1eSg8v1ceD8DrXwE1"
      ],
      "type": "rare_overlap",
      "via": null,
      "via_checked": null,
      "words": "CxeK…Ey68 and Cgy8…FdoJ both traded 7 uncommon coins over 2 days (the rarest traded by 6 wallets)"
    }
  ],
  "edges_cut": false,
  "format": "ownership/2",
  "graduated_at": "2026-12-19T08:00:00Z",
  "groups": {
    "coordination": [
      {
        "capped": false,
        "claim": "coordination, not ownership",
        "coins": [
          "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
          "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
          "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
          "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
          "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
          "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
          "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
          "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
          "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
          "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
        ],
        "coins_count": 10,
        "core": [
          "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
          "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
        ],
        "early_buying_pct": 20.0,
        "error_rate": {
          "co_entry": {
            "strong": {
              "value": null,
              "words": "not yet measured"
            }
          },
          "co_excite": {
            "moderate": {
              "value": null,
              "words": "not yet measured"
            }
          },
          "rare_overlap": {
            "weak": {
              "value": null,
              "words": "not yet measured"
            }
          },
          "same_playbook": {
            "moderate": {
              "value": null,
              "words": "not yet measured"
            }
          },
          "same_settings": {
            "moderate": {
              "value": null,
              "words": "not yet measured"
            }
          }
        },
        "families": [
          "overlap",
          "playbook",
          "settings",
          "timing"
        ],
        "id": "e0bb88848ed34851",
        "internal": true,
        "kind": "coordination",
        "links": [
          {
            "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
            "about": "both wallets entered the same coins within a few slots of each other, more often than chance allows",
            "alternative": "both may react to the same public signal (a launch, a listing, a post) with fast tools; timing shows coordination, never one owner",
            "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
            "base_rate": null,
            "channel": "coordination",
            "claim": "coordination, not ownership",
            "coins": [
              "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
              "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
              "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
              "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
              "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
              "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
              "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
              "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
              "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
              "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
            ],
            "coins_count": 10,
            "error_rate": {
              "value": null,
              "words": "not yet measured"
            },
            "evidence": [
              "abababababababababababababababababababababababababababababababab"
            ],
            "family": "timing",
            "found": null,
            "internal": true,
            "method": "co_trading",
            "path": null,
            "statistic": {
              "a_first": 0,
              "b_first": 0,
              "delta_slots": 2,
              "expected": 1.5,
              "p": 5.918445352826328e-09,
              "q": 1.1836890705652656e-08,
              "same_slot": 10,
              "shared_coins": 10,
              "stratum": 1,
              "support": 10,
              "survives_any_coin": true
            },
            "strength": "strong",
            "tier": "behaviour",
            "txs": [
              "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
              "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
              "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
              "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
              "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa",
              "4V6mkj6fqXEeE8E5d2cC3HXHLCbw2gAMMzunnuwf6VyDxmmQmA3CkRBWeCwozatRFMfZApscbiRoefBmJgHKqr9B",
              "4nzUg2kjj83Acc2o8MjpUpiA6M3a6VLsJKt9ET7iPyL9KZP1bP3pv2Kk4z5qpLvDUfQbcspp17WKvPxZveM89eho",
              "5CSXJbtFZfXEaXpPCNQVpWJu3ea4GRDxVCMXTPnicfYKR4KzMVvHfy4XeCQzuYCF9KPTTVUzwVaz9g5pyeCnX5Mg",
              "5GvGaEeMfgCVVmJ9SrRJn8Qj3McRi12aQrU8ab9ourqbPKzNGAzzagpQg3qyrDkhdqMi9aEngSgB9zgKtpbLLwbM",
              "5XCKdVpUYcNcKNZog6hwR2JFkgsw2PiL9rarqaEdXzG3EZaW3Y4mo93FKiYzZXtpAqUyFXf9wEsStr4hVraX2en2",
              "5urAAhSQF25GEzmCgWXLNryknZcHQv8hpn8UBnhFKdvkxHVUwFnb5b3SyVWSF7K9xxtjLSqbjJMA3ub4VvVdrBnq",
              "6wjDCfDU6dS9AEoLWt6C3HP59cLrtJotLkbbFLojSGco1ZwqPJJF4maty25VvCpi9WSeYaFFNnjBvnmkZK3Wsvz",
              "7eWinWZemB5wqCXpDxxQ8Gu1QsLVpuaFUJHKuwf9qA8B84YeExRKt28GeiGV2Ps6VkWEibADZmWExv7ahqXEtEC",
              "PvUwSS3HJTSxXNP9QrcaQ2o916c1kQH68xNABiGr64nR69k1KuqtmdjNrGNSBbKaLkqGjcQpoWRNAKXP7BHe1Uc",
              "TBN6r6vV6aWr6tyFXTXDq8xwApj3ngqz8rzUpzG4LbXaKwXBc4pcEQSQdp768htPvmhWwMj345cZRNvpewHYPBs",
              "qhubHWFnAb62vWz5T52CeEKS1WpiAhcmRA1tCZqFgVbqnKSkSY5VhgZZAs6NQZioTDzH3BkNgddCDCcyimN24WQ"
            ],
            "type": "co_entry",
            "via": null,
            "via_checked": null,
            "words": "7por…TeaQ and 7ktZ…iKFh entered 10 of the 10 coins both traded within 2 slots of each other (chance alone: about 1.5; 30 coins read)"
          },
          {
            "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
            "about": "one wallet traded the same coins within a lag of the other (seconds to minutes, not the same moment), in more coins than the coins' own crowds and the wallets' own timing allow",
            "alternative": "both may react, with different delays, to the same signals (a post, an alert, a price move) without acting together",
            "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
            "base_rate": null,
            "channel": "coordination",
            "claim": "coordination, not ownership",
            "coins": [
              "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
              "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
              "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
              "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
              "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
              "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
              "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
              "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
              "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
              "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
            ],
            "coins_count": 10,
            "error_rate": {
              "value": null,
              "words": "not yet measured"
            },
            "evidence": [
              "abababababababababababababababababababababababababababababababab"
            ],
            "family": "timing",
            "found": null,
            "internal": true,
            "method": "excitation",
            "path": null,
            "statistic": {
              "a_first": 0,
              "b_first": 0,
              "delta_slots": 13,
              "expected": 1.03,
              "p": 5.120000000000003e-10,
              "q": 1.0240000000000006e-09,
              "same_slot": 10,
              "shared_coins": 10,
              "stratum": 1,
              "support": 10,
              "survives_any_coin": true
            },
            "strength": "moderate",
            "tier": "behaviour",
            "txs": [
              "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
              "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
              "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
              "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
              "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa",
              "4V6mkj6fqXEeE8E5d2cC3HXHLCbw2gAMMzunnuwf6VyDxmmQmA3CkRBWeCwozatRFMfZApscbiRoefBmJgHKqr9B",
              "4nzUg2kjj83Acc2o8MjpUpiA6M3a6VLsJKt9ET7iPyL9KZP1bP3pv2Kk4z5qpLvDUfQbcspp17WKvPxZveM89eho",
              "5CSXJbtFZfXEaXpPCNQVpWJu3ea4GRDxVCMXTPnicfYKR4KzMVvHfy4XeCQzuYCF9KPTTVUzwVaz9g5pyeCnX5Mg",
              "5GvGaEeMfgCVVmJ9SrRJn8Qj3McRi12aQrU8ab9ourqbPKzNGAzzagpQg3qyrDkhdqMi9aEngSgB9zgKtpbLLwbM",
              "5XCKdVpUYcNcKNZog6hwR2JFkgsw2PiL9rarqaEdXzG3EZaW3Y4mo93FKiYzZXtpAqUyFXf9wEsStr4hVraX2en2",
              "5urAAhSQF25GEzmCgWXLNryknZcHQv8hpn8UBnhFKdvkxHVUwFnb5b3SyVWSF7K9xxtjLSqbjJMA3ub4VvVdrBnq",
              "6wjDCfDU6dS9AEoLWt6C3HP59cLrtJotLkbbFLojSGco1ZwqPJJF4maty25VvCpi9WSeYaFFNnjBvnmkZK3Wsvz",
              "7eWinWZemB5wqCXpDxxQ8Gu1QsLVpuaFUJHKuwf9qA8B84YeExRKt28GeiGV2Ps6VkWEibADZmWExv7ahqXEtEC",
              "PvUwSS3HJTSxXNP9QrcaQ2o916c1kQH68xNABiGr64nR69k1KuqtmdjNrGNSBbKaLkqGjcQpoWRNAKXP7BHe1Uc",
              "TBN6r6vV6aWr6tyFXTXDq8xwApj3ngqz8rzUpzG4LbXaKwXBc4pcEQSQdp768htPvmhWwMj345cZRNvpewHYPBs",
              "qhubHWFnAb62vWz5T52CeEKS1WpiAhcmRA1tCZqFgVbqnKSkSY5VhgZZAs6NQZioTDzH3BkNgddCDCcyimN24WQ"
            ],
            "type": "co_excite",
            "via": null,
            "via_checked": null,
            "words": "7por…TeaQ and 7ktZ…iKFh traded 10 of the 10 coins both traded within 5 s of each other (chance alone: about 1.0; 30 coins read)"
          },
          {
            "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
            "about": "both wallets played the same coins the same uncommon way (entry timing, size, buys, exit timing, gain, share sold), more often than the coins' crowds and their own habits allow",
            "alternative": "the same trading app or strategy, set up the same way by different people",
            "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
            "base_rate": null,
            "channel": "coordination",
            "claim": "coordination, not ownership",
            "coins": [
              "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
              "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
              "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
              "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
              "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
              "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
              "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
              "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
              "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
              "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
            ],
            "coins_count": 10,
            "error_rate": {
              "value": null,
              "words": "not yet measured"
            },
            "evidence": [
              "abababababababababababababababababababababababababababababababab"
            ],
            "family": "playbook",
            "found": null,
            "internal": true,
            "method": "playbooks",
            "path": null,
            "statistic": {
              "a_first": 0,
              "b_first": 0,
              "delta_slots": 0,
              "expected": 4.42,
              "p": 0.00028233890675201026,
              "q": 0.0005646778135040205,
              "same_slot": 0,
              "shared_coins": 10,
              "stratum": 1,
              "support": 10,
              "survives_any_coin": true
            },
            "strength": "moderate",
            "tier": "behaviour",
            "txs": [
              "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
              "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
              "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
              "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
              "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa",
              "4V6mkj6fqXEeE8E5d2cC3HXHLCbw2gAMMzunnuwf6VyDxmmQmA3CkRBWeCwozatRFMfZApscbiRoefBmJgHKqr9B",
              "4nzUg2kjj83Acc2o8MjpUpiA6M3a6VLsJKt9ET7iPyL9KZP1bP3pv2Kk4z5qpLvDUfQbcspp17WKvPxZveM89eho",
              "5CSXJbtFZfXEaXpPCNQVpWJu3ea4GRDxVCMXTPnicfYKR4KzMVvHfy4XeCQzuYCF9KPTTVUzwVaz9g5pyeCnX5Mg",
              "5GvGaEeMfgCVVmJ9SrRJn8Qj3McRi12aQrU8ab9ourqbPKzNGAzzagpQg3qyrDkhdqMi9aEngSgB9zgKtpbLLwbM",
              "5XCKdVpUYcNcKNZog6hwR2JFkgsw2PiL9rarqaEdXzG3EZaW3Y4mo93FKiYzZXtpAqUyFXf9wEsStr4hVraX2en2",
              "5urAAhSQF25GEzmCgWXLNryknZcHQv8hpn8UBnhFKdvkxHVUwFnb5b3SyVWSF7K9xxtjLSqbjJMA3ub4VvVdrBnq",
              "6wjDCfDU6dS9AEoLWt6C3HP59cLrtJotLkbbFLojSGco1ZwqPJJF4maty25VvCpi9WSeYaFFNnjBvnmkZK3Wsvz",
              "7eWinWZemB5wqCXpDxxQ8Gu1QsLVpuaFUJHKuwf9qA8B84YeExRKt28GeiGV2Ps6VkWEibADZmWExv7ahqXEtEC",
              "PvUwSS3HJTSxXNP9QrcaQ2o916c1kQH68xNABiGr64nR69k1KuqtmdjNrGNSBbKaLkqGjcQpoWRNAKXP7BHe1Uc",
              "TBN6r6vV6aWr6tyFXTXDq8xwApj3ngqz8rzUpzG4LbXaKwXBc4pcEQSQdp768htPvmhWwMj345cZRNvpewHYPBs",
              "qhubHWFnAb62vWz5T52CeEKS1WpiAhcmRA1tCZqFgVbqnKSkSY5VhgZZAs6NQZioTDzH3BkNgddCDCcyimN24WQ"
            ],
            "type": "same_playbook",
            "via": null,
            "via_checked": null,
            "words": "7por…TeaQ and 7ktZ…iKFh played 10 of the same coins the same uncommon way"
          },
          {
            "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
            "about": "both wallets' trades were sent with the same uncommon settings (compute limit and price, tip, programs, how token accounts were opened)",
            "alternative": "wallets set up with the same trading software and the same custom settings",
            "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
            "base_rate": 2,
            "channel": "coordination",
            "claim": "coordination, not ownership",
            "coins": [
              "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
            ],
            "coins_count": 1,
            "error_rate": {
              "value": null,
              "words": "not yet measured"
            },
            "evidence": [
              "cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd"
            ],
            "family": "settings",
            "found": null,
            "internal": true,
            "method": "fingerprints",
            "path": null,
            "statistic": null,
            "strength": "moderate",
            "tier": "behaviour",
            "txs": [
              "4fFhrWA3xL89NuPV9wNbvPNZjbHTWa58A3MRTLSTzq9q1XeVxFN9KGGNbyULwym9ZZuS77LbJaZ2wabJXPgckm8q",
              "5gY84bkYamey3eQ9JKyKPeTtS69L42d6CZq6nucCtctWnGLgKMmToKZYrStH6tzfeub3VDqyzQsgJMetTy3j2Ytj"
            ],
            "type": "same_settings",
            "via": null,
            "via_checked": null,
            "words": "7por…TeaQ and 7ktZ…iKFh sent trades with the same uncommon settings (2 wallets use it)"
          },
          {
            "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
            "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
            "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
            "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
            "base_rate": null,
            "channel": "coordination",
            "claim": "coordination, not ownership",
            "coins": [
              "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
              "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
              "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
              "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
              "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
              "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
              "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
              "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
              "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
              "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
            ],
            "coins_count": 10,
            "error_rate": {
              "value": null,
              "words": "not yet measured"
            },
            "evidence": [
              "abababababababababababababababababababababababababababababababab"
            ],
            "family": "overlap",
            "found": null,
            "internal": true,
            "method": "overlap",
            "path": null,
            "statistic": {
              "a_first": 0,
              "b_first": 0,
              "delta_slots": 0,
              "expected": 1.8,
              "p": 0.006978003025527424,
              "q": 0.006978003025527424,
              "same_slot": 0,
              "shared_coins": 10,
              "stratum": 1,
              "support": 10,
              "survives_any_coin": false
            },
            "strength": "weak",
            "tier": "behaviour",
            "txs": [
              "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
              "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
              "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
              "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
              "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa",
              "4V6mkj6fqXEeE8E5d2cC3HXHLCbw2gAMMzunnuwf6VyDxmmQmA3CkRBWeCwozatRFMfZApscbiRoefBmJgHKqr9B",
              "4nzUg2kjj83Acc2o8MjpUpiA6M3a6VLsJKt9ET7iPyL9KZP1bP3pv2Kk4z5qpLvDUfQbcspp17WKvPxZveM89eho",
              "5CSXJbtFZfXEaXpPCNQVpWJu3ea4GRDxVCMXTPnicfYKR4KzMVvHfy4XeCQzuYCF9KPTTVUzwVaz9g5pyeCnX5Mg",
              "5GvGaEeMfgCVVmJ9SrRJn8Qj3McRi12aQrU8ab9ourqbPKzNGAzzagpQg3qyrDkhdqMi9aEngSgB9zgKtpbLLwbM",
              "5XCKdVpUYcNcKNZog6hwR2JFkgsw2PiL9rarqaEdXzG3EZaW3Y4mo93FKiYzZXtpAqUyFXf9wEsStr4hVraX2en2",
              "5urAAhSQF25GEzmCgWXLNryknZcHQv8hpn8UBnhFKdvkxHVUwFnb5b3SyVWSF7K9xxtjLSqbjJMA3ub4VvVdrBnq",
              "6wjDCfDU6dS9AEoLWt6C3HP59cLrtJotLkbbFLojSGco1ZwqPJJF4maty25VvCpi9WSeYaFFNnjBvnmkZK3Wsvz",
              "7eWinWZemB5wqCXpDxxQ8Gu1QsLVpuaFUJHKuwf9qA8B84YeExRKt28GeiGV2Ps6VkWEibADZmWExv7ahqXEtEC",
              "PvUwSS3HJTSxXNP9QrcaQ2o916c1kQH68xNABiGr64nR69k1KuqtmdjNrGNSBbKaLkqGjcQpoWRNAKXP7BHe1Uc",
              "TBN6r6vV6aWr6tyFXTXDq8xwApj3ngqz8rzUpzG4LbXaKwXBc4pcEQSQdp768htPvmhWwMj345cZRNvpewHYPBs",
              "qhubHWFnAb62vWz5T52CeEKS1WpiAhcmRA1tCZqFgVbqnKSkSY5VhgZZAs6NQZioTDzH3BkNgddCDCcyimN24WQ"
            ],
            "type": "rare_overlap",
            "via": null,
            "via_checked": null,
            "words": "7por…TeaQ and 7ktZ…iKFh both traded 10 uncommon coins over 2 days (the rarest traded by 8 wallets)"
          }
        ],
        "links_shown": 5,
        "members": [
          "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
          "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
        ],
        "members_here": 2,
        "robustness": 1.0,
        "robustness_words": "holds with any one piece of its evidence left out",
        "size": 2,
        "strength": "strong",
        "types": [
          "co_entry",
          "co_excite",
          "rare_overlap",
          "same_playbook",
          "same_settings"
        ],
        "words": "2 wallets moving together: trading the same uncommon coins, playing coins the same way, the same uncommon trade settings and entering or selling the same coins within moments, across 10 coins (coordination, not ownership)"
      }
    ],
    "ownership": [
      {
        "capped": false,
        "claim": "likely one operator: a paper trail joins them",
        "coins": [],
        "coins_count": 0,
        "core": [
          "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
          "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw"
        ],
        "early_buying_pct": 20.0,
        "error_rate": {
          "funded": {
            "strong": {
              "value": null,
              "words": "not yet measured"
            }
          }
        },
        "families": [
          "funding"
        ],
        "id": "da59091e3e72a979",
        "internal": false,
        "kind": "ownership",
        "links": [
          {
            "a": "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
            "about": "one wallet sent the other its first SOL",
            "alternative": "anyone can send a wallet its first SOL: a friend, a payment, a giveaway",
            "b": "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw",
            "base_rate": 1,
            "channel": "ownership",
            "claim": "a paper trail between them",
            "coins": [],
            "coins_count": 0,
            "error_rate": {
              "value": null,
              "words": "not yet measured"
            },
            "evidence": [
              "0909"
            ],
            "family": "funding",
            "found": null,
            "internal": false,
            "method": "funding",
            "path": null,
            "statistic": null,
            "strength": "strong",
            "tier": "paper_trail",
            "txs": [
              "fund-8AQLAv"
            ],
            "type": "funded",
            "via": null,
            "via_checked": null,
            "words": "86V3…SysE sent 8AQL…CKBw its first SOL"
          }
        ],
        "links_shown": 1,
        "members": [
          "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
          "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw"
        ],
        "members_here": 2,
        "robustness": 0.0,
        "robustness_words": "rests on one piece of evidence",
        "size": 2,
        "strength": "strong",
        "types": [
          "funded"
        ],
        "words": "2 wallets joined by a paper trail: funding (first SOL)"
      }
    ]
  },
  "internal": true,
  "kind": "coin",
  "mint": "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
  "ownership_map": {
    "built_at": "2026-12-22T14:15:39.897927Z",
    "largest_entity_pct": null,
    "largest_entity_wallets": null,
    "largest_wallet_pct": null,
    "nakamoto": null,
    "slot": 1,
    "stage": "15m",
    "url": "/api/v1/ownership/swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC"
  },
  "pool": "4ahfaxgYLok1PoFu7qHhRPuRwR9fhNPTcdKn69Nkbf6U",
  "run": {
    "built_at": "2026-12-20T12:00:00Z",
    "coins": 30,
    "from": "2026-12-06T12:00:00Z",
    "id": 1,
    "method": "ownership/2.1",
    "to": "2026-12-20T12:00:00Z",
    "wallets": 30
  },
  "sources": [
    "solana"
  ],
  "symbol": "C3",
  "trades": [
    {
      "side": "buy",
      "sol": 0.1,
      "t": 0.0,
      "wallet": "7tj9biW3KRJ7EEWmVUGigHiouCTXhV2dzcyvwma7Cyu7"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 58.8,
      "wallet": "Bswb3UyeD1pUTaGiE6WvqwFpJZsQSEY1xhJePCDTHdvp"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 124.4,
      "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 124.4,
      "wallet": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 143.6,
      "wallet": "C9cmcgqgaD1P1wGjyHpc1SLsHCiD8VHJCKyGciPrGyDe"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 228.4,
      "wallet": "CRHxBthiwQCHaJGmiV8HAwRvFqZ1pk2aRxdtrEaFGJWU"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 313.2,
      "wallet": "Cgy8m6ZmJbPC8fGoTgRxLSWyEUPpWzmrfbJX5kkeFdoJ"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 320.0,
      "wallet": "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 398.0,
      "wallet": "CxeKLJRofna6h2GqCsjdVwc2D7EdDFX8uDy9KGw3Ey68"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 600.0,
      "wallet": "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw"
    }
  ],
  "trades_cut": false,
  "words": {
    "headline": "10 wallets bought in the windows read; 1 group joined by a paper trail among them; 1 moving together (coordination, not ownership).",
    "notes": [
      "Moving together is coordination, not ownership: wallets that act at the same moments may be run by different people using the same tools or reacting to the same signal. One owner is said only when a paper trail (funding, transfers, transactions signed together, a lookup table one controls) backs it."
    ]
  }
} as const

/** The same for a holder with the owner setting holders_see_unvalidated on: the coordination marked unvalidated. */
export const coinVisualUnvalidated = {
  "behaviour": {
    "public": false,
    "shown": true,
    "unvalidated": true,
    "words": null
  },
  "buyers": [
    {
      "buys": 1,
      "creator": false,
      "first_s": 124.4,
      "groups": [
        "e0bb88848ed34851"
      ],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "7ktZ…iKFh",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 124.4,
      "groups": [
        "e0bb88848ed34851"
      ],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "7por…TeaQ",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 0.0,
      "groups": [],
      "left_out": true,
      "role": "sniper",
      "roles": [
        "sniper",
        "every_launch"
      ],
      "sells": 0,
      "short": "7tj9…Cyu7",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "7tj9biW3KRJ7EEWmVUGigHiouCTXhV2dzcyvwma7Cyu7"
    },
    {
      "buys": 1,
      "creator": true,
      "first_s": 320.0,
      "groups": [
        "da59091e3e72a979"
      ],
      "left_out": false,
      "role": "creator",
      "roles": [],
      "sells": 0,
      "short": "86V3…SysE",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 600.0,
      "groups": [
        "da59091e3e72a979"
      ],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "8AQL…CKBw",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 58.8,
      "groups": [],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "Bswb…Hdvp",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "Bswb3UyeD1pUTaGiE6WvqwFpJZsQSEY1xhJePCDTHdvp"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 143.6,
      "groups": [],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "C9cm…GyDe",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "C9cmcgqgaD1P1wGjyHpc1SLsHCiD8VHJCKyGciPrGyDe"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 228.4,
      "groups": [],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "CRHx…GJWU",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "CRHxBthiwQCHaJGmiV8HAwRvFqZ1pk2aRxdtrEaFGJWU"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 313.2,
      "groups": [],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "Cgy8…FdoJ",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "Cgy8m6ZmJbPC8fGoTgRxLSWyEUPpWzmrfbJX5kkeFdoJ"
    },
    {
      "buys": 1,
      "creator": false,
      "first_s": 398.0,
      "groups": [],
      "left_out": false,
      "role": "holder",
      "roles": [],
      "sells": 0,
      "short": "CxeK…Ey68",
      "sol_in": 0.1,
      "sol_out": 0.0,
      "wallet": "CxeKLJRofna6h2GqCsjdVwc2D7EdDFX8uDy9KGw3Ey68"
    }
  ],
  "buyers_total": 10,
  "coverage": {
    "expired": false,
    "read": true,
    "windows": [
      {
        "from": "2026-12-19T08:00:00Z",
        "kind": "pool_first",
        "state": "done",
        "swaps": 10,
        "to": "2026-12-19T08:15:00Z"
      }
    ],
    "words": [
      "the pool's first minutes: read (10 swaps)"
    ]
  },
  "early_buying": {
    "roles": [
      {
        "early_buying_pct": 10.0,
        "role": "every_launch",
        "wallets": 1
      },
      {
        "early_buying_pct": 10.0,
        "role": "sniper",
        "wallets": 1
      }
    ],
    "sol": 1.0,
    "wallets": 10
  },
  "edges": [
    {
      "a": "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
      "about": "one wallet sent the other its first SOL",
      "alternative": "anyone can send a wallet its first SOL: a friend, a payment, a giveaway",
      "b": "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw",
      "base_rate": 1,
      "channel": "ownership",
      "claim": "a paper trail between them",
      "coins": [],
      "coins_count": 0,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "0909"
      ],
      "family": "funding",
      "found": null,
      "internal": false,
      "method": "funding",
      "path": null,
      "statistic": null,
      "strength": "strong",
      "tier": "paper_trail",
      "txs": [
        "fund-8AQLAv"
      ],
      "type": "funded",
      "via": null,
      "via_checked": null,
      "words": "86V3…SysE sent 8AQL…CKBw its first SOL"
    },
    {
      "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
      "about": "both wallets entered the same coins within a few slots of each other, more often than chance allows",
      "alternative": "both may react to the same public signal (a launch, a listing, a post) with fast tools; timing shows coordination, never one owner",
      "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
        "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
        "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
        "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
        "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_count": 10,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "timing",
      "found": null,
      "internal": false,
      "method": "co_trading",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 2,
        "expected": 1.5,
        "p": 5.918445352826328e-09,
        "q": 1.1836890705652656e-08,
        "same_slot": 10,
        "shared_coins": 10,
        "stratum": 1,
        "support": 10,
        "survives_any_coin": true
      },
      "strength": "strong",
      "tier": "behaviour",
      "txs": [
        "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
        "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
        "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
        "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
        "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
      ],
      "type": "co_entry",
      "unvalidated": true,
      "via": null,
      "via_checked": null,
      "words": "7por…TeaQ and 7ktZ…iKFh entered 10 of the 10 coins both traded within 2 slots of each other (chance alone: about 1.5; 30 coins read)"
    },
    {
      "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
      "about": "one wallet traded the same coins within a lag of the other (seconds to minutes, not the same moment), in more coins than the coins' own crowds and the wallets' own timing allow",
      "alternative": "both may react, with different delays, to the same signals (a post, an alert, a price move) without acting together",
      "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
        "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
        "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
        "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
        "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_count": 10,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "timing",
      "found": null,
      "internal": false,
      "method": "excitation",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 13,
        "expected": 1.03,
        "p": 5.120000000000003e-10,
        "q": 1.0240000000000006e-09,
        "same_slot": 10,
        "shared_coins": 10,
        "stratum": 1,
        "support": 10,
        "survives_any_coin": true
      },
      "strength": "moderate",
      "tier": "behaviour",
      "txs": [
        "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
        "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
        "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
        "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
        "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
      ],
      "type": "co_excite",
      "unvalidated": true,
      "via": null,
      "via_checked": null,
      "words": "7por…TeaQ and 7ktZ…iKFh traded 10 of the 10 coins both traded within 5 s of each other (chance alone: about 1.0; 30 coins read)"
    },
    {
      "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
      "about": "both wallets played the same coins the same uncommon way (entry timing, size, buys, exit timing, gain, share sold), more often than the coins' crowds and their own habits allow",
      "alternative": "the same trading app or strategy, set up the same way by different people",
      "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
        "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
        "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
        "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
        "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_count": 10,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "playbook",
      "found": null,
      "internal": false,
      "method": "playbooks",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 0,
        "expected": 4.42,
        "p": 0.00028233890675201026,
        "q": 0.0005646778135040205,
        "same_slot": 0,
        "shared_coins": 10,
        "stratum": 1,
        "support": 10,
        "survives_any_coin": true
      },
      "strength": "moderate",
      "tier": "behaviour",
      "txs": [
        "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
        "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
        "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
        "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
        "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
      ],
      "type": "same_playbook",
      "unvalidated": true,
      "via": null,
      "via_checked": null,
      "words": "7por…TeaQ and 7ktZ…iKFh played 10 of the same coins the same uncommon way"
    },
    {
      "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
      "about": "both wallets' trades were sent with the same uncommon settings (compute limit and price, tip, programs, how token accounts were opened)",
      "alternative": "wallets set up with the same trading software and the same custom settings",
      "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
      "base_rate": 2,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_count": 1,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd"
      ],
      "family": "settings",
      "found": null,
      "internal": false,
      "method": "fingerprints",
      "path": null,
      "statistic": null,
      "strength": "moderate",
      "tier": "behaviour",
      "txs": [
        "4fFhrWA3xL89NuPV9wNbvPNZjbHTWa58A3MRTLSTzq9q1XeVxFN9KGGNbyULwym9ZZuS77LbJaZ2wabJXPgckm8q",
        "5gY84bkYamey3eQ9JKyKPeTtS69L42d6CZq6nucCtctWnGLgKMmToKZYrStH6tzfeub3VDqyzQsgJMetTy3j2Ytj"
      ],
      "type": "same_settings",
      "unvalidated": true,
      "via": null,
      "via_checked": null,
      "words": "7por…TeaQ and 7ktZ…iKFh sent trades with the same uncommon settings (2 wallets use it)"
    },
    {
      "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
      "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
      "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
      "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
        "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
        "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
        "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
        "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_count": 10,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "overlap",
      "found": null,
      "internal": false,
      "method": "overlap",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 0,
        "expected": 1.8,
        "p": 0.006978003025527424,
        "q": 0.006978003025527424,
        "same_slot": 0,
        "shared_coins": 10,
        "stratum": 1,
        "support": 10,
        "survives_any_coin": false
      },
      "strength": "weak",
      "tier": "behaviour",
      "txs": [
        "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
        "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
        "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
        "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
        "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
      ],
      "type": "rare_overlap",
      "unvalidated": true,
      "via": null,
      "via_checked": null,
      "words": "7por…TeaQ and 7ktZ…iKFh both traded 10 uncommon coins over 2 days (the rarest traded by 8 wallets)"
    },
    {
      "a": "Bswb3UyeD1pUTaGiE6WvqwFpJZsQSEY1xhJePCDTHdvp",
      "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
      "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
      "b": "C9cmcgqgaD1P1wGjyHpc1SLsHCiD8VHJCKyGciPrGyDe",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3EKkiwNLWqoUbzFkPrmKbtUB4EweE6f4STzevYUmezeL",
        "2xea9jWJ9eca3dFiefTeSPP85c6qXqunCqL2h2JNffMW",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2RJD1KnDRGEkvuFfAGrJ7PD28LRE9LRDjZznDywagzmr",
        "29d2S7vB453rNYFdR5Ycwt7y9haRT5fwVwL9zTmBhfV2",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC"
      ],
      "coins_count": 7,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "overlap",
      "found": null,
      "internal": false,
      "method": "overlap",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 0,
        "expected": 0.8,
        "p": 0.001116139550423445,
        "q": 0.006445705903695395,
        "same_slot": 0,
        "shared_coins": 7,
        "stratum": 0,
        "support": 7,
        "survives_any_coin": false
      },
      "strength": "weak",
      "tier": "behaviour",
      "txs": [
        "26vBhLjHL55Q1RLSYCg5Q4b7vdSuuZBcNFE77p39N3qwQ5GFGis8kEgVvj2EPm8yPZAdVfKGWo9MEffXjppS2cbz",
        "2L1BwG8vh93YE3JyiCMGP1jyWSWzqA39k1X9Ghh4jNjo2GCLvnYMrG14yRr4JdYAftbpUnudWDkFYwYdSSYRKLzy",
        "2epRyrhHvwQnuvfhSXGcvFE56EkMtBkWiiuCeiSocCcCwjjAouGAUDrkqnHLnvDm8SkKH1aZf1e37aQvmN2Vsfbm",
        "2uK8bT1vaYqFThW1huiWykKVy2T8XWHYmXdEPmCqbjJfDbWEo2y1rCrBpMhtBDHxmeyodwGd465nEEHQ4wCsDM8U",
        "3H5XM4tb6PiDP4462PHramh6ngbqP7a8Rr55mLZSYzwJ3CyK9n7GexKFQK6FRWtRWdUUsQcpiWcUGRTx66Vfcinh"
      ],
      "type": "rare_overlap",
      "unvalidated": true,
      "via": null,
      "via_checked": null,
      "words": "Bswb…Hdvp and C9cm…GyDe both traded 7 uncommon coins over 2 days (the rarest traded by 6 wallets)"
    },
    {
      "a": "Bswb3UyeD1pUTaGiE6WvqwFpJZsQSEY1xhJePCDTHdvp",
      "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
      "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
      "b": "CRHxBthiwQCHaJGmiV8HAwRvFqZ1pk2aRxdtrEaFGJWU",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3EKkiwNLWqoUbzFkPrmKbtUB4EweE6f4STzevYUmezeL",
        "2xea9jWJ9eca3dFiefTeSPP85c6qXqunCqL2h2JNffMW",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2RJD1KnDRGEkvuFfAGrJ7PD28LRE9LRDjZznDywagzmr",
        "29d2S7vB453rNYFdR5Ycwt7y9haRT5fwVwL9zTmBhfV2",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC"
      ],
      "coins_count": 7,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "overlap",
      "found": null,
      "internal": false,
      "method": "overlap",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 0,
        "expected": 0.8,
        "p": 0.001116139550423445,
        "q": 0.006445705903695395,
        "same_slot": 0,
        "shared_coins": 7,
        "stratum": 0,
        "support": 7,
        "survives_any_coin": false
      },
      "strength": "weak",
      "tier": "behaviour",
      "txs": [
        "27kEs6SUozaUCqAUFSZ7xFWKE5kbef7AofNUdDhSVQdkqnqXpPX5ajXyEHH72UtrXLVMbsaAeF6mvRZzJXi4dHAQ",
        "2epRyrhHvwQnuvfhSXGcvFE56EkMtBkWiiuCeiSocCcCwjjAouGAUDrkqnHLnvDm8SkKH1aZf1e37aQvmN2Vsfbm",
        "3H5XM4tb6PiDP4462PHramh6ngbqP7a8Rr55mLZSYzwJ3CyK9n7GexKFQK6FRWtRWdUUsQcpiWcUGRTx66Vfcinh",
        "4R7ijZLpTdzENHhwK4jgZWyTXG7XZM3vHiH2UsP92czxAVjGaRV7jB4XxUXUeewWJwpEZpVqHESx65K3iyJzUZhp",
        "4UyksyxqLiGPNrSKcewuK7aGbocVecYmu3XYa3j8tH1EUi7SYSBPx874GVwDRQcAXiGgxE2wprvjY8DwZEJJHGhp"
      ],
      "type": "rare_overlap",
      "unvalidated": true,
      "via": null,
      "via_checked": null,
      "words": "Bswb…Hdvp and CRHx…GJWU both traded 7 uncommon coins over 2 days (the rarest traded by 6 wallets)"
    },
    {
      "a": "Bswb3UyeD1pUTaGiE6WvqwFpJZsQSEY1xhJePCDTHdvp",
      "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
      "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
      "b": "Cgy8m6ZmJbPC8fGoTgRxLSWyEUPpWzmrfbJX5kkeFdoJ",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3EKkiwNLWqoUbzFkPrmKbtUB4EweE6f4STzevYUmezeL",
        "2xea9jWJ9eca3dFiefTeSPP85c6qXqunCqL2h2JNffMW",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2RJD1KnDRGEkvuFfAGrJ7PD28LRE9LRDjZznDywagzmr",
        "29d2S7vB453rNYFdR5Ycwt7y9haRT5fwVwL9zTmBhfV2",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC"
      ],
      "coins_count": 7,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "overlap",
      "found": null,
      "internal": false,
      "method": "overlap",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 0,
        "expected": 0.8,
        "p": 0.001116139550423445,
        "q": 0.006445705903695395,
        "same_slot": 0,
        "shared_coins": 7,
        "stratum": 0,
        "support": 7,
        "survives_any_coin": false
      },
      "strength": "weak",
      "tier": "behaviour",
      "txs": [
        "29tWRaXoeSosBQd2ixTaDJBgcXDbT2KJiXMazdzJbJMJ7LDX6MbpDyM1EgRsTSc48hHDVfKtxFxi5vqvoPSEvp6m",
        "2epRyrhHvwQnuvfhSXGcvFE56EkMtBkWiiuCeiSocCcCwjjAouGAUDrkqnHLnvDm8SkKH1aZf1e37aQvmN2Vsfbm",
        "2kASY3mBSxAfMv9Sqxm6Mu74AePZyY2S8RfY7m5Z4bMudjzr7FkBk9yoG6EupeJwQiwoyNyPnnoTey2Px6ysMXp6",
        "3A4Yhoy5nMiNKZ7zBku5PF5Nt1PWrL35bt82Ux66cGWXkUEBPEnLefMQbe3uVAYRqChkTCwn9AC1dXdbPEvx8Mba",
        "3H5XM4tb6PiDP4462PHramh6ngbqP7a8Rr55mLZSYzwJ3CyK9n7GexKFQK6FRWtRWdUUsQcpiWcUGRTx66Vfcinh"
      ],
      "type": "rare_overlap",
      "unvalidated": true,
      "via": null,
      "via_checked": null,
      "words": "Bswb…Hdvp and Cgy8…FdoJ both traded 7 uncommon coins over 2 days (the rarest traded by 6 wallets)"
    },
    {
      "a": "Bswb3UyeD1pUTaGiE6WvqwFpJZsQSEY1xhJePCDTHdvp",
      "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
      "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
      "b": "CxeKLJRofna6h2GqCsjdVwc2D7EdDFX8uDy9KGw3Ey68",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3EKkiwNLWqoUbzFkPrmKbtUB4EweE6f4STzevYUmezeL",
        "2xea9jWJ9eca3dFiefTeSPP85c6qXqunCqL2h2JNffMW",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2RJD1KnDRGEkvuFfAGrJ7PD28LRE9LRDjZznDywagzmr",
        "29d2S7vB453rNYFdR5Ycwt7y9haRT5fwVwL9zTmBhfV2",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC"
      ],
      "coins_count": 7,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "overlap",
      "found": null,
      "internal": false,
      "method": "overlap",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 0,
        "expected": 0.8,
        "p": 0.001116139550423445,
        "q": 0.006445705903695395,
        "same_slot": 0,
        "shared_coins": 7,
        "stratum": 0,
        "support": 7,
        "survives_any_coin": false
      },
      "strength": "weak",
      "tier": "behaviour",
      "txs": [
        "21T9mhkEjWh76XqY1Rk6oaC7q59tb5C6Dbw9YFtKFGRJ7p86HfFMPgYs99MsWm4fQXgVc6dG9TXNwE9m7PDHnc9t",
        "2epRyrhHvwQnuvfhSXGcvFE56EkMtBkWiiuCeiSocCcCwjjAouGAUDrkqnHLnvDm8SkKH1aZf1e37aQvmN2Vsfbm",
        "3H5XM4tb6PiDP4462PHramh6ngbqP7a8Rr55mLZSYzwJ3CyK9n7GexKFQK6FRWtRWdUUsQcpiWcUGRTx66Vfcinh",
        "3SuwV3uLrP8ThJK2E3QCHE5AicTRGxN4MYFaPEHcRgnyzoM3ZRVjTGDQUdFd3GQfxocRKZTkPE3S8XjqZBNLb3f3",
        "4UyksyxqLiGPNrSKcewuK7aGbocVecYmu3XYa3j8tH1EUi7SYSBPx874GVwDRQcAXiGgxE2wprvjY8DwZEJJHGhp"
      ],
      "type": "rare_overlap",
      "unvalidated": true,
      "via": null,
      "via_checked": null,
      "words": "CxeK…Ey68 and Bswb…Hdvp both traded 7 uncommon coins over 2 days (the rarest traded by 6 wallets)"
    },
    {
      "a": "C9cmcgqgaD1P1wGjyHpc1SLsHCiD8VHJCKyGciPrGyDe",
      "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
      "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
      "b": "CRHxBthiwQCHaJGmiV8HAwRvFqZ1pk2aRxdtrEaFGJWU",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3EKkiwNLWqoUbzFkPrmKbtUB4EweE6f4STzevYUmezeL",
        "2xea9jWJ9eca3dFiefTeSPP85c6qXqunCqL2h2JNffMW",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2RJD1KnDRGEkvuFfAGrJ7PD28LRE9LRDjZznDywagzmr",
        "29d2S7vB453rNYFdR5Ycwt7y9haRT5fwVwL9zTmBhfV2",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC"
      ],
      "coins_count": 7,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "overlap",
      "found": null,
      "internal": false,
      "method": "overlap",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 0,
        "expected": 0.8,
        "p": 0.001116139550423445,
        "q": 0.006445705903695395,
        "same_slot": 0,
        "shared_coins": 7,
        "stratum": 0,
        "support": 7,
        "survives_any_coin": false
      },
      "strength": "weak",
      "tier": "behaviour",
      "txs": [
        "26vBhLjHL55Q1RLSYCg5Q4b7vdSuuZBcNFE77p39N3qwQ5GFGis8kEgVvj2EPm8yPZAdVfKGWo9MEffXjppS2cbz",
        "27kEs6SUozaUCqAUFSZ7xFWKE5kbef7AofNUdDhSVQdkqnqXpPX5ajXyEHH72UtrXLVMbsaAeF6mvRZzJXi4dHAQ",
        "2L1BwG8vh93YE3JyiCMGP1jyWSWzqA39k1X9Ghh4jNjo2GCLvnYMrG14yRr4JdYAftbpUnudWDkFYwYdSSYRKLzy",
        "2uK8bT1vaYqFThW1huiWykKVy2T8XWHYmXdEPmCqbjJfDbWEo2y1rCrBpMhtBDHxmeyodwGd465nEEHQ4wCsDM8U",
        "3kshKC3xLuzQgHDUHXqTEaNhqDKyiGm3p423i2A9MsdoiSdLVuBhAJQ6AyyFBesJgHRAubeurwagvF3NdWprwKws"
      ],
      "type": "rare_overlap",
      "unvalidated": true,
      "via": null,
      "via_checked": null,
      "words": "C9cm…GyDe and CRHx…GJWU both traded 7 uncommon coins over 2 days (the rarest traded by 6 wallets)"
    },
    {
      "a": "C9cmcgqgaD1P1wGjyHpc1SLsHCiD8VHJCKyGciPrGyDe",
      "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
      "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
      "b": "Cgy8m6ZmJbPC8fGoTgRxLSWyEUPpWzmrfbJX5kkeFdoJ",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3EKkiwNLWqoUbzFkPrmKbtUB4EweE6f4STzevYUmezeL",
        "2xea9jWJ9eca3dFiefTeSPP85c6qXqunCqL2h2JNffMW",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2RJD1KnDRGEkvuFfAGrJ7PD28LRE9LRDjZznDywagzmr",
        "29d2S7vB453rNYFdR5Ycwt7y9haRT5fwVwL9zTmBhfV2",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC"
      ],
      "coins_count": 7,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "overlap",
      "found": null,
      "internal": false,
      "method": "overlap",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 0,
        "expected": 0.8,
        "p": 0.001116139550423445,
        "q": 0.006445705903695395,
        "same_slot": 0,
        "shared_coins": 7,
        "stratum": 0,
        "support": 7,
        "survives_any_coin": false
      },
      "strength": "weak",
      "tier": "behaviour",
      "txs": [
        "26vBhLjHL55Q1RLSYCg5Q4b7vdSuuZBcNFE77p39N3qwQ5GFGis8kEgVvj2EPm8yPZAdVfKGWo9MEffXjppS2cbz",
        "29tWRaXoeSosBQd2ixTaDJBgcXDbT2KJiXMazdzJbJMJ7LDX6MbpDyM1EgRsTSc48hHDVfKtxFxi5vqvoPSEvp6m",
        "2L1BwG8vh93YE3JyiCMGP1jyWSWzqA39k1X9Ghh4jNjo2GCLvnYMrG14yRr4JdYAftbpUnudWDkFYwYdSSYRKLzy",
        "2kASY3mBSxAfMv9Sqxm6Mu74AePZyY2S8RfY7m5Z4bMudjzr7FkBk9yoG6EupeJwQiwoyNyPnnoTey2Px6ysMXp6",
        "2uK8bT1vaYqFThW1huiWykKVy2T8XWHYmXdEPmCqbjJfDbWEo2y1rCrBpMhtBDHxmeyodwGd465nEEHQ4wCsDM8U"
      ],
      "type": "rare_overlap",
      "unvalidated": true,
      "via": null,
      "via_checked": null,
      "words": "C9cm…GyDe and Cgy8…FdoJ both traded 7 uncommon coins over 2 days (the rarest traded by 6 wallets)"
    },
    {
      "a": "C9cmcgqgaD1P1wGjyHpc1SLsHCiD8VHJCKyGciPrGyDe",
      "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
      "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
      "b": "CxeKLJRofna6h2GqCsjdVwc2D7EdDFX8uDy9KGw3Ey68",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3EKkiwNLWqoUbzFkPrmKbtUB4EweE6f4STzevYUmezeL",
        "2xea9jWJ9eca3dFiefTeSPP85c6qXqunCqL2h2JNffMW",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2RJD1KnDRGEkvuFfAGrJ7PD28LRE9LRDjZznDywagzmr",
        "29d2S7vB453rNYFdR5Ycwt7y9haRT5fwVwL9zTmBhfV2",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC"
      ],
      "coins_count": 7,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "overlap",
      "found": null,
      "internal": false,
      "method": "overlap",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 0,
        "expected": 0.8,
        "p": 0.001116139550423445,
        "q": 0.006445705903695395,
        "same_slot": 0,
        "shared_coins": 7,
        "stratum": 0,
        "support": 7,
        "survives_any_coin": false
      },
      "strength": "weak",
      "tier": "behaviour",
      "txs": [
        "21T9mhkEjWh76XqY1Rk6oaC7q59tb5C6Dbw9YFtKFGRJ7p86HfFMPgYs99MsWm4fQXgVc6dG9TXNwE9m7PDHnc9t",
        "26vBhLjHL55Q1RLSYCg5Q4b7vdSuuZBcNFE77p39N3qwQ5GFGis8kEgVvj2EPm8yPZAdVfKGWo9MEffXjppS2cbz",
        "2L1BwG8vh93YE3JyiCMGP1jyWSWzqA39k1X9Ghh4jNjo2GCLvnYMrG14yRr4JdYAftbpUnudWDkFYwYdSSYRKLzy",
        "2uK8bT1vaYqFThW1huiWykKVy2T8XWHYmXdEPmCqbjJfDbWEo2y1rCrBpMhtBDHxmeyodwGd465nEEHQ4wCsDM8U",
        "3SuwV3uLrP8ThJK2E3QCHE5AicTRGxN4MYFaPEHcRgnyzoM3ZRVjTGDQUdFd3GQfxocRKZTkPE3S8XjqZBNLb3f3"
      ],
      "type": "rare_overlap",
      "unvalidated": true,
      "via": null,
      "via_checked": null,
      "words": "CxeK…Ey68 and C9cm…GyDe both traded 7 uncommon coins over 2 days (the rarest traded by 6 wallets)"
    },
    {
      "a": "CRHxBthiwQCHaJGmiV8HAwRvFqZ1pk2aRxdtrEaFGJWU",
      "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
      "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
      "b": "Cgy8m6ZmJbPC8fGoTgRxLSWyEUPpWzmrfbJX5kkeFdoJ",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3EKkiwNLWqoUbzFkPrmKbtUB4EweE6f4STzevYUmezeL",
        "2xea9jWJ9eca3dFiefTeSPP85c6qXqunCqL2h2JNffMW",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2RJD1KnDRGEkvuFfAGrJ7PD28LRE9LRDjZznDywagzmr",
        "29d2S7vB453rNYFdR5Ycwt7y9haRT5fwVwL9zTmBhfV2",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC"
      ],
      "coins_count": 7,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "overlap",
      "found": null,
      "internal": false,
      "method": "overlap",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 0,
        "expected": 0.8,
        "p": 0.001116139550423445,
        "q": 0.006445705903695395,
        "same_slot": 0,
        "shared_coins": 7,
        "stratum": 0,
        "support": 7,
        "survives_any_coin": false
      },
      "strength": "weak",
      "tier": "behaviour",
      "txs": [
        "27kEs6SUozaUCqAUFSZ7xFWKE5kbef7AofNUdDhSVQdkqnqXpPX5ajXyEHH72UtrXLVMbsaAeF6mvRZzJXi4dHAQ",
        "29tWRaXoeSosBQd2ixTaDJBgcXDbT2KJiXMazdzJbJMJ7LDX6MbpDyM1EgRsTSc48hHDVfKtxFxi5vqvoPSEvp6m",
        "2kASY3mBSxAfMv9Sqxm6Mu74AePZyY2S8RfY7m5Z4bMudjzr7FkBk9yoG6EupeJwQiwoyNyPnnoTey2Px6ysMXp6",
        "3A4Yhoy5nMiNKZ7zBku5PF5Nt1PWrL35bt82Ux66cGWXkUEBPEnLefMQbe3uVAYRqChkTCwn9AC1dXdbPEvx8Mba",
        "3cHCtVTgLCzmq6JRmDHkRwVbipZTXqbRUDvD9xtJt8cZyFwytR4g9PdTHjpDCnre5ScCkVupK5btSSkjhh6fh2FT"
      ],
      "type": "rare_overlap",
      "unvalidated": true,
      "via": null,
      "via_checked": null,
      "words": "CRHx…GJWU and Cgy8…FdoJ both traded 7 uncommon coins over 2 days (the rarest traded by 6 wallets)"
    },
    {
      "a": "CRHxBthiwQCHaJGmiV8HAwRvFqZ1pk2aRxdtrEaFGJWU",
      "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
      "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
      "b": "CxeKLJRofna6h2GqCsjdVwc2D7EdDFX8uDy9KGw3Ey68",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3EKkiwNLWqoUbzFkPrmKbtUB4EweE6f4STzevYUmezeL",
        "2xea9jWJ9eca3dFiefTeSPP85c6qXqunCqL2h2JNffMW",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2RJD1KnDRGEkvuFfAGrJ7PD28LRE9LRDjZznDywagzmr",
        "29d2S7vB453rNYFdR5Ycwt7y9haRT5fwVwL9zTmBhfV2",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC"
      ],
      "coins_count": 7,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "overlap",
      "found": null,
      "internal": false,
      "method": "overlap",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 0,
        "expected": 0.8,
        "p": 0.001116139550423445,
        "q": 0.006445705903695395,
        "same_slot": 0,
        "shared_coins": 7,
        "stratum": 0,
        "support": 7,
        "survives_any_coin": false
      },
      "strength": "weak",
      "tier": "behaviour",
      "txs": [
        "21T9mhkEjWh76XqY1Rk6oaC7q59tb5C6Dbw9YFtKFGRJ7p86HfFMPgYs99MsWm4fQXgVc6dG9TXNwE9m7PDHnc9t",
        "27kEs6SUozaUCqAUFSZ7xFWKE5kbef7AofNUdDhSVQdkqnqXpPX5ajXyEHH72UtrXLVMbsaAeF6mvRZzJXi4dHAQ",
        "3SuwV3uLrP8ThJK2E3QCHE5AicTRGxN4MYFaPEHcRgnyzoM3ZRVjTGDQUdFd3GQfxocRKZTkPE3S8XjqZBNLb3f3",
        "4R7ijZLpTdzENHhwK4jgZWyTXG7XZM3vHiH2UsP92czxAVjGaRV7jB4XxUXUeewWJwpEZpVqHESx65K3iyJzUZhp",
        "4XFuG1LaEw14RmJdpSU8gaZUyHnJurwYc6j78r2k9Vw2RYFoR87m7VqTV4Ddh4XwvDctwc9XebSJjJSTbS8Wpwf5"
      ],
      "type": "rare_overlap",
      "unvalidated": true,
      "via": null,
      "via_checked": null,
      "words": "CxeK…Ey68 and CRHx…GJWU both traded 7 uncommon coins over 2 days (the rarest traded by 6 wallets)"
    },
    {
      "a": "Cgy8m6ZmJbPC8fGoTgRxLSWyEUPpWzmrfbJX5kkeFdoJ",
      "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
      "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
      "b": "CxeKLJRofna6h2GqCsjdVwc2D7EdDFX8uDy9KGw3Ey68",
      "base_rate": null,
      "channel": "coordination",
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3EKkiwNLWqoUbzFkPrmKbtUB4EweE6f4STzevYUmezeL",
        "2xea9jWJ9eca3dFiefTeSPP85c6qXqunCqL2h2JNffMW",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2RJD1KnDRGEkvuFfAGrJ7PD28LRE9LRDjZznDywagzmr",
        "29d2S7vB453rNYFdR5Ycwt7y9haRT5fwVwL9zTmBhfV2",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC"
      ],
      "coins_count": 7,
      "error_rate": {
        "value": null,
        "words": "not yet measured"
      },
      "evidence": [
        "abababababababababababababababababababababababababababababababab"
      ],
      "family": "overlap",
      "found": null,
      "internal": false,
      "method": "overlap",
      "path": null,
      "statistic": {
        "a_first": 0,
        "b_first": 0,
        "delta_slots": 0,
        "expected": 0.8,
        "p": 0.001116139550423445,
        "q": 0.006445705903695395,
        "same_slot": 0,
        "shared_coins": 7,
        "stratum": 0,
        "support": 7,
        "survives_any_coin": false
      },
      "strength": "weak",
      "tier": "behaviour",
      "txs": [
        "21T9mhkEjWh76XqY1Rk6oaC7q59tb5C6Dbw9YFtKFGRJ7p86HfFMPgYs99MsWm4fQXgVc6dG9TXNwE9m7PDHnc9t",
        "29tWRaXoeSosBQd2ixTaDJBgcXDbT2KJiXMazdzJbJMJ7LDX6MbpDyM1EgRsTSc48hHDVfKtxFxi5vqvoPSEvp6m",
        "2kASY3mBSxAfMv9Sqxm6Mu74AePZyY2S8RfY7m5Z4bMudjzr7FkBk9yoG6EupeJwQiwoyNyPnnoTey2Px6ysMXp6",
        "3A4Yhoy5nMiNKZ7zBku5PF5Nt1PWrL35bt82Ux66cGWXkUEBPEnLefMQbe3uVAYRqChkTCwn9AC1dXdbPEvx8Mba",
        "3SuwV3uLrP8ThJK2E3QCHE5AicTRGxN4MYFaPEHcRgnyzoM3ZRVjTGDQUdFd3GQfxocRKZTkPE3S8XjqZBNLb3f3"
      ],
      "type": "rare_overlap",
      "unvalidated": true,
      "via": null,
      "via_checked": null,
      "words": "CxeK…Ey68 and Cgy8…FdoJ both traded 7 uncommon coins over 2 days (the rarest traded by 6 wallets)"
    }
  ],
  "edges_cut": false,
  "format": "ownership/2",
  "graduated_at": "2026-12-19T08:00:00Z",
  "groups": {
    "coordination": [
      {
        "capped": false,
        "claim": "coordination, not ownership",
        "coins": [
          "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
          "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
          "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
          "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
          "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
          "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
          "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
          "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
          "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
          "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
        ],
        "coins_count": 10,
        "core": [
          "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
          "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
        ],
        "early_buying_pct": 20.0,
        "error_rate": {
          "co_entry": {
            "strong": {
              "value": null,
              "words": "not yet measured"
            }
          },
          "co_excite": {
            "moderate": {
              "value": null,
              "words": "not yet measured"
            }
          },
          "rare_overlap": {
            "weak": {
              "value": null,
              "words": "not yet measured"
            }
          },
          "same_playbook": {
            "moderate": {
              "value": null,
              "words": "not yet measured"
            }
          },
          "same_settings": {
            "moderate": {
              "value": null,
              "words": "not yet measured"
            }
          }
        },
        "families": [
          "overlap",
          "playbook",
          "settings",
          "timing"
        ],
        "id": "e0bb88848ed34851",
        "internal": false,
        "kind": "coordination",
        "links": [
          {
            "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
            "about": "both wallets entered the same coins within a few slots of each other, more often than chance allows",
            "alternative": "both may react to the same public signal (a launch, a listing, a post) with fast tools; timing shows coordination, never one owner",
            "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
            "base_rate": null,
            "channel": "coordination",
            "claim": "coordination, not ownership",
            "coins": [
              "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
              "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
              "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
              "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
              "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
              "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
              "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
              "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
              "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
              "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
            ],
            "coins_count": 10,
            "error_rate": {
              "value": null,
              "words": "not yet measured"
            },
            "evidence": [
              "abababababababababababababababababababababababababababababababab"
            ],
            "family": "timing",
            "found": null,
            "internal": false,
            "method": "co_trading",
            "path": null,
            "statistic": {
              "a_first": 0,
              "b_first": 0,
              "delta_slots": 2,
              "expected": 1.5,
              "p": 5.918445352826328e-09,
              "q": 1.1836890705652656e-08,
              "same_slot": 10,
              "shared_coins": 10,
              "stratum": 1,
              "support": 10,
              "survives_any_coin": true
            },
            "strength": "strong",
            "tier": "behaviour",
            "txs": [
              "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
              "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
              "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
              "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
              "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
            ],
            "type": "co_entry",
            "unvalidated": true,
            "via": null,
            "via_checked": null,
            "words": "7por…TeaQ and 7ktZ…iKFh entered 10 of the 10 coins both traded within 2 slots of each other (chance alone: about 1.5; 30 coins read)"
          },
          {
            "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
            "about": "one wallet traded the same coins within a lag of the other (seconds to minutes, not the same moment), in more coins than the coins' own crowds and the wallets' own timing allow",
            "alternative": "both may react, with different delays, to the same signals (a post, an alert, a price move) without acting together",
            "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
            "base_rate": null,
            "channel": "coordination",
            "claim": "coordination, not ownership",
            "coins": [
              "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
              "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
              "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
              "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
              "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
              "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
              "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
              "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
              "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
              "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
            ],
            "coins_count": 10,
            "error_rate": {
              "value": null,
              "words": "not yet measured"
            },
            "evidence": [
              "abababababababababababababababababababababababababababababababab"
            ],
            "family": "timing",
            "found": null,
            "internal": false,
            "method": "excitation",
            "path": null,
            "statistic": {
              "a_first": 0,
              "b_first": 0,
              "delta_slots": 13,
              "expected": 1.03,
              "p": 5.120000000000003e-10,
              "q": 1.0240000000000006e-09,
              "same_slot": 10,
              "shared_coins": 10,
              "stratum": 1,
              "support": 10,
              "survives_any_coin": true
            },
            "strength": "moderate",
            "tier": "behaviour",
            "txs": [
              "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
              "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
              "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
              "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
              "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
            ],
            "type": "co_excite",
            "unvalidated": true,
            "via": null,
            "via_checked": null,
            "words": "7por…TeaQ and 7ktZ…iKFh traded 10 of the 10 coins both traded within 5 s of each other (chance alone: about 1.0; 30 coins read)"
          },
          {
            "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
            "about": "both wallets played the same coins the same uncommon way (entry timing, size, buys, exit timing, gain, share sold), more often than the coins' crowds and their own habits allow",
            "alternative": "the same trading app or strategy, set up the same way by different people",
            "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
            "base_rate": null,
            "channel": "coordination",
            "claim": "coordination, not ownership",
            "coins": [
              "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
              "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
              "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
              "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
              "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
              "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
              "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
              "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
              "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
              "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
            ],
            "coins_count": 10,
            "error_rate": {
              "value": null,
              "words": "not yet measured"
            },
            "evidence": [
              "abababababababababababababababababababababababababababababababab"
            ],
            "family": "playbook",
            "found": null,
            "internal": false,
            "method": "playbooks",
            "path": null,
            "statistic": {
              "a_first": 0,
              "b_first": 0,
              "delta_slots": 0,
              "expected": 4.42,
              "p": 0.00028233890675201026,
              "q": 0.0005646778135040205,
              "same_slot": 0,
              "shared_coins": 10,
              "stratum": 1,
              "support": 10,
              "survives_any_coin": true
            },
            "strength": "moderate",
            "tier": "behaviour",
            "txs": [
              "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
              "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
              "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
              "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
              "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
            ],
            "type": "same_playbook",
            "unvalidated": true,
            "via": null,
            "via_checked": null,
            "words": "7por…TeaQ and 7ktZ…iKFh played 10 of the same coins the same uncommon way"
          },
          {
            "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
            "about": "both wallets' trades were sent with the same uncommon settings (compute limit and price, tip, programs, how token accounts were opened)",
            "alternative": "wallets set up with the same trading software and the same custom settings",
            "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
            "base_rate": 2,
            "channel": "coordination",
            "claim": "coordination, not ownership",
            "coins": [
              "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
            ],
            "coins_count": 1,
            "error_rate": {
              "value": null,
              "words": "not yet measured"
            },
            "evidence": [
              "cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd"
            ],
            "family": "settings",
            "found": null,
            "internal": false,
            "method": "fingerprints",
            "path": null,
            "statistic": null,
            "strength": "moderate",
            "tier": "behaviour",
            "txs": [
              "4fFhrWA3xL89NuPV9wNbvPNZjbHTWa58A3MRTLSTzq9q1XeVxFN9KGGNbyULwym9ZZuS77LbJaZ2wabJXPgckm8q",
              "5gY84bkYamey3eQ9JKyKPeTtS69L42d6CZq6nucCtctWnGLgKMmToKZYrStH6tzfeub3VDqyzQsgJMetTy3j2Ytj"
            ],
            "type": "same_settings",
            "unvalidated": true,
            "via": null,
            "via_checked": null,
            "words": "7por…TeaQ and 7ktZ…iKFh sent trades with the same uncommon settings (2 wallets use it)"
          },
          {
            "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
            "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
            "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
            "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
            "base_rate": null,
            "channel": "coordination",
            "claim": "coordination, not ownership",
            "coins": [
              "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
              "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
              "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
              "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
              "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
              "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
              "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
              "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
              "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
              "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
            ],
            "coins_count": 10,
            "error_rate": {
              "value": null,
              "words": "not yet measured"
            },
            "evidence": [
              "abababababababababababababababababababababababababababababababab"
            ],
            "family": "overlap",
            "found": null,
            "internal": false,
            "method": "overlap",
            "path": null,
            "statistic": {
              "a_first": 0,
              "b_first": 0,
              "delta_slots": 0,
              "expected": 1.8,
              "p": 0.006978003025527424,
              "q": 0.006978003025527424,
              "same_slot": 0,
              "shared_coins": 10,
              "stratum": 1,
              "support": 10,
              "survives_any_coin": false
            },
            "strength": "weak",
            "tier": "behaviour",
            "txs": [
              "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
              "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
              "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
              "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
              "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
            ],
            "type": "rare_overlap",
            "unvalidated": true,
            "via": null,
            "via_checked": null,
            "words": "7por…TeaQ and 7ktZ…iKFh both traded 10 uncommon coins over 2 days (the rarest traded by 8 wallets)"
          }
        ],
        "links_shown": 5,
        "members": [
          "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
          "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
        ],
        "members_here": 2,
        "robustness": 1.0,
        "robustness_words": "holds with any one piece of its evidence left out",
        "size": 2,
        "strength": "strong",
        "types": [
          "co_entry",
          "co_excite",
          "rare_overlap",
          "same_playbook",
          "same_settings"
        ],
        "unvalidated": true,
        "words": "2 wallets moving together: trading the same uncommon coins, playing coins the same way, the same uncommon trade settings and entering or selling the same coins within moments, across 10 coins (coordination, not ownership)"
      }
    ],
    "ownership": [
      {
        "capped": false,
        "claim": "likely one operator: a paper trail joins them",
        "coins": [],
        "coins_count": 0,
        "core": [
          "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
          "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw"
        ],
        "early_buying_pct": 20.0,
        "error_rate": {
          "funded": {
            "strong": {
              "value": null,
              "words": "not yet measured"
            }
          }
        },
        "families": [
          "funding"
        ],
        "id": "da59091e3e72a979",
        "internal": false,
        "kind": "ownership",
        "links": [
          {
            "a": "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
            "about": "one wallet sent the other its first SOL",
            "alternative": "anyone can send a wallet its first SOL: a friend, a payment, a giveaway",
            "b": "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw",
            "base_rate": 1,
            "channel": "ownership",
            "claim": "a paper trail between them",
            "coins": [],
            "coins_count": 0,
            "error_rate": {
              "value": null,
              "words": "not yet measured"
            },
            "evidence": [
              "0909"
            ],
            "family": "funding",
            "found": null,
            "internal": false,
            "method": "funding",
            "path": null,
            "statistic": null,
            "strength": "strong",
            "tier": "paper_trail",
            "txs": [
              "fund-8AQLAv"
            ],
            "type": "funded",
            "via": null,
            "via_checked": null,
            "words": "86V3…SysE sent 8AQL…CKBw its first SOL"
          }
        ],
        "links_shown": 1,
        "members": [
          "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
          "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw"
        ],
        "members_here": 2,
        "robustness": 0.0,
        "robustness_words": "rests on one piece of evidence",
        "size": 2,
        "strength": "strong",
        "types": [
          "funded"
        ],
        "words": "2 wallets joined by a paper trail: funding (first SOL)"
      }
    ]
  },
  "internal": false,
  "kind": "coin",
  "mint": "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
  "ownership_map": {
    "built_at": "2026-12-22T14:15:39.897927Z",
    "largest_entity_pct": null,
    "largest_entity_wallets": null,
    "largest_wallet_pct": null,
    "nakamoto": null,
    "slot": 1,
    "stage": "15m",
    "url": "/api/v1/ownership/swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC"
  },
  "pool": "4ahfaxgYLok1PoFu7qHhRPuRwR9fhNPTcdKn69Nkbf6U",
  "run": {
    "built_at": "2026-12-20T12:00:00Z",
    "coins": 30,
    "from": "2026-12-06T12:00:00Z",
    "id": 1,
    "method": "ownership/2.1",
    "to": "2026-12-20T12:00:00Z",
    "wallets": 30
  },
  "sources": [
    "solana"
  ],
  "symbol": "C3",
  "trades": [
    {
      "side": "buy",
      "sol": 0.1,
      "t": 0.0,
      "wallet": "7tj9biW3KRJ7EEWmVUGigHiouCTXhV2dzcyvwma7Cyu7"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 58.8,
      "wallet": "Bswb3UyeD1pUTaGiE6WvqwFpJZsQSEY1xhJePCDTHdvp"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 124.4,
      "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 124.4,
      "wallet": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 143.6,
      "wallet": "C9cmcgqgaD1P1wGjyHpc1SLsHCiD8VHJCKyGciPrGyDe"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 228.4,
      "wallet": "CRHxBthiwQCHaJGmiV8HAwRvFqZ1pk2aRxdtrEaFGJWU"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 313.2,
      "wallet": "Cgy8m6ZmJbPC8fGoTgRxLSWyEUPpWzmrfbJX5kkeFdoJ"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 320.0,
      "wallet": "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 398.0,
      "wallet": "CxeKLJRofna6h2GqCsjdVwc2D7EdDFX8uDy9KGw3Ey68"
    },
    {
      "side": "buy",
      "sol": 0.1,
      "t": 600.0,
      "wallet": "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw"
    }
  ],
  "trades_cut": false,
  "words": {
    "headline": "10 wallets bought in the windows read; 1 group joined by a paper trail among them; 1 moving together (coordination, not ownership).",
    "notes": [
      "Coordination marked \"not yet validated\" is shown before the validation report has measured it, at the owner's choice: its error rate isn't known yet, and some of it may be chance or a shared tool rather than coordination.",
      "Moving together is coordination, not ownership: wallets that act at the same moments may be run by different people using the same tools or reacting to the same signal. One owner is said only when a paper trail (funding, transfers, transactions signed together, a lookup table one controls) backs it."
    ]
  }
} as const

/** The coordination scanner as a holder sees it before behaviour is validated: paper-trail groups only. */
export const scanVisitor = {
  "behaviour": {
    "public": false,
    "shown": false,
    "unvalidated": false,
    "words": "Behavioural findings (wallets moving together) are being validated and aren't shown yet: they appear only once a published validation shows they are right at least 90% of the time with two independent kinds of evidence. Until then this page shows coverage, roles, trading facts and paper-trail links only."
  },
  "families": [
    {
      "family": "alt_authority",
      "groups": 1
    },
    {
      "family": "co_signed",
      "groups": 1
    },
    {
      "family": "funding",
      "groups": 1
    }
  ],
  "filters": {
    "channel": "all",
    "family": null,
    "limit": 24,
    "min_size": 2,
    "offset": 0,
    "sort": "strength",
    "tier": null
  },
  "format": "ownership/2",
  "internal": false,
  "items": [
    {
      "capped": false,
      "claim": "likely one operator: a paper trail joins them",
      "coins": [],
      "coins_bought_together": [
        {
          "mint": "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
          "symbol": "C3"
        }
      ],
      "coins_count": 0,
      "coins_together": 1,
      "core": [
        "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
        "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw"
      ],
      "error_rate": {
        "funded": {
          "strong": {
            "value": null,
            "words": "not yet measured"
          }
        }
      },
      "families": [
        "funding"
      ],
      "id": "da59091e3e72a979",
      "internal": false,
      "kind": "ownership",
      "links": [
        {
          "a": "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
          "about": "one wallet sent the other its first SOL",
          "alternative": "anyone can send a wallet its first SOL: a friend, a payment, a giveaway",
          "b": "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw",
          "base_rate": 1,
          "channel": "ownership",
          "claim": "a paper trail between them",
          "coins": [],
          "coins_count": 0,
          "error_rate": {
            "value": null,
            "words": "not yet measured"
          },
          "evidence": [
            "0909"
          ],
          "family": "funding",
          "found": null,
          "internal": false,
          "method": "funding",
          "path": null,
          "statistic": null,
          "strength": "strong",
          "tier": "paper_trail",
          "txs": [
            "fund-8AQLAv"
          ],
          "type": "funded",
          "via": null,
          "via_checked": null,
          "words": "86V3…SysE sent 8AQL…CKBw its first SOL"
        }
      ],
      "links_shown": 1,
      "members": [
        "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
        "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw"
      ],
      "members_info": [
        {
          "role": "holder",
          "short": "86V3…SysE",
          "sol_in": 0.1,
          "wallet": "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE"
        },
        {
          "role": "holder",
          "short": "8AQL…CKBw",
          "sol_in": 0.1,
          "wallet": "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw"
        }
      ],
      "robustness": 0.0,
      "robustness_words": "rests on one piece of evidence",
      "size": 2,
      "sol_in": 0.2,
      "strength": "strong",
      "tier": "paper_trail",
      "types": [
        "funded"
      ],
      "words": "2 wallets joined by a paper trail: funding (first SOL)"
    },
    {
      "capped": false,
      "claim": "likely one operator: a paper trail joins them",
      "coins": [
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_bought_together": [],
      "coins_count": 1,
      "coins_together": 0,
      "core": [
        "82ZjtKS4W1tZWR1nN4vZG3GLPWsw3cQH7SKF4XfJheYX",
        "7xeSk1y3uibLNKmGvmbdyAVa9MfjNYiTZ2eb19chxKDp"
      ],
      "error_rate": {
        "paid_for": {
          "strong": {
            "value": null,
            "words": "not yet measured"
          }
        }
      },
      "families": [
        "co_signed"
      ],
      "id": "6e3c556db0847478",
      "internal": false,
      "kind": "ownership",
      "links": [
        {
          "a": "7xeSk1y3uibLNKmGvmbdyAVa9MfjNYiTZ2eb19chxKDp",
          "about": "one wallet paid the fee of the other's trade (both signed it)",
          "alternative": "a relayer or a trading service can pay its users' fees",
          "b": "82ZjtKS4W1tZWR1nN4vZG3GLPWsw3cQH7SKF4XfJheYX",
          "base_rate": 1,
          "channel": "ownership",
          "claim": "a paper trail between them",
          "coins": [
            "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
          ],
          "coins_count": 1,
          "error_rate": {
            "value": null,
            "words": "not yet measured"
          },
          "evidence": [
            "abababababababababababababababababababababababababababababababab"
          ],
          "family": "co_signed",
          "found": null,
          "internal": false,
          "method": "fingerprints",
          "path": null,
          "statistic": null,
          "strength": "strong",
          "tier": "paper_trail",
          "txs": [
            "3PTdohQA16PnzauomsW5135epc3KH9XhTHyw3r3KrCzDyKc9ugA9kNqeUjJMuLKwvsAbR6trbAWoJsax8dD7NPoQ"
          ],
          "type": "paid_for",
          "via": null,
          "via_checked": null,
          "words": "7xeS…xKDp paid the fee of 82Zj…heYX's trade (1 wallet uses it)"
        }
      ],
      "links_shown": 1,
      "members": [
        "82ZjtKS4W1tZWR1nN4vZG3GLPWsw3cQH7SKF4XfJheYX",
        "7xeSk1y3uibLNKmGvmbdyAVa9MfjNYiTZ2eb19chxKDp"
      ],
      "members_info": [
        {
          "role": "holder",
          "short": "82Zj…heYX",
          "sol_in": 0.0,
          "wallet": "82ZjtKS4W1tZWR1nN4vZG3GLPWsw3cQH7SKF4XfJheYX"
        },
        {
          "role": "pays_for_others",
          "short": "7xeS…xKDp",
          "sol_in": 0.0,
          "wallet": "7xeSk1y3uibLNKmGvmbdyAVa9MfjNYiTZ2eb19chxKDp"
        }
      ],
      "robustness": 0.0,
      "robustness_words": "rests on one piece of evidence",
      "size": 2,
      "sol_in": 0.0,
      "strength": "strong",
      "tier": "paper_trail",
      "types": [
        "paid_for"
      ],
      "words": "2 wallets joined by a paper trail: transactions signed together, across 1 coin"
    },
    {
      "capped": false,
      "claim": "likely one operator: a paper trail joins them",
      "coins": [
        "21nS9Wz9sUTQ6MkcYUtnN8aSfPA26xJJP7zqshfzCzqc"
      ],
      "coins_bought_together": [],
      "coins_count": 1,
      "coins_together": 0,
      "core": [
        "8NADbpm7TWNhCsGKYZZ9iR89cJvwQvqNuUeXMRtJSKA4",
        "8JEvTXJ6sD5U4n1p7GEERYMPN9ijjs9ZM4ysJ3qhgyqM"
      ],
      "error_rate": {
        "alt_authority": {
          "strong": {
            "value": null,
            "words": "not yet measured"
          }
        }
      },
      "families": [
        "alt_authority"
      ],
      "id": "e9ac46ba73403c1b",
      "internal": false,
      "kind": "ownership",
      "links": [
        {
          "a": "8JEvTXJ6sD5U4n1p7GEERYMPN9ijjs9ZM4ysJ3qhgyqM",
          "about": "one wallet's trades use an address lookup table the other controls",
          "alternative": "a table's owner can share it with others (a bot service does for its users)",
          "b": "8NADbpm7TWNhCsGKYZZ9iR89cJvwQvqNuUeXMRtJSKA4",
          "base_rate": 2,
          "channel": "ownership",
          "claim": "a paper trail between them",
          "coins": [
            "21nS9Wz9sUTQ6MkcYUtnN8aSfPA26xJJP7zqshfzCzqc"
          ],
          "coins_count": 1,
          "error_rate": {
            "value": null,
            "words": "not yet measured"
          },
          "evidence": [
            "cd2c88c9e0b905fd171289a58156fb6a3fee2b4a89787941258e2e308d58efe7",
            "cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd"
          ],
          "family": "alt_authority",
          "found": null,
          "internal": false,
          "method": "fingerprints",
          "path": null,
          "statistic": null,
          "strength": "strong",
          "tier": "paper_trail",
          "txs": [
            "3AyLQUdedxhoviTUtP7QRqMgn3Uq1uoTDRDnskDmkALV3auMVezJoCfYfeBZoY1aH7SWnGinvQtiQVvjYb3K56Kq"
          ],
          "type": "alt_authority",
          "via": "8dqQB2d9phZbmEGMHkrpsvDCawmk7Baf97K9ax4hReSt",
          "via_checked": null,
          "words": "8NAD…SKA4's trades use a lookup table 8JEv…gyqM controls (2 wallets use it)"
        }
      ],
      "links_shown": 1,
      "members": [
        "8NADbpm7TWNhCsGKYZZ9iR89cJvwQvqNuUeXMRtJSKA4",
        "8JEvTXJ6sD5U4n1p7GEERYMPN9ijjs9ZM4ysJ3qhgyqM"
      ],
      "members_info": [
        {
          "role": "holder",
          "short": "8NAD…SKA4",
          "sol_in": 0.0,
          "wallet": "8NADbpm7TWNhCsGKYZZ9iR89cJvwQvqNuUeXMRtJSKA4"
        },
        {
          "role": "holder",
          "short": "8JEv…gyqM",
          "sol_in": 0.0,
          "wallet": "8JEvTXJ6sD5U4n1p7GEERYMPN9ijjs9ZM4ysJ3qhgyqM"
        }
      ],
      "robustness": 0.0,
      "robustness_words": "rests on one piece of evidence",
      "size": 2,
      "sol_in": 0.0,
      "strength": "strong",
      "tier": "paper_trail",
      "types": [
        "alt_authority"
      ],
      "words": "2 wallets joined by a paper trail: a lookup table one of them controls, across 1 coin"
    }
  ],
  "kind": "scan",
  "run": {
    "built_at": "2026-12-20T12:00:00Z",
    "coins": 30,
    "from": "2026-12-06T12:00:00Z",
    "id": 1,
    "method": "ownership/2.1",
    "to": "2026-12-20T12:00:00Z",
    "wallets": 30
  },
  "sources": [
    "solana"
  ],
  "total": 3,
  "words": {
    "headline": "3 groups match in the latest run: 3 joined by a paper trail; groups moving together are being validated.",
    "notes": [
      "Behavioural findings (wallets moving together) are being validated and aren't shown yet: they appear only once a published validation shows they are right at least 90% of the time with two independent kinds of evidence. Until then this page shows coverage, roles, trading facts and paper-trail links only.",
      "Groups are listed by the strength of their evidence (transactions signed together, then other paper trails, then moving together; then strength, robustness, size and coins bought together): an order of evidence, never a judgement of the wallets.",
      "Moving together is coordination, not ownership: wallets that act at the same moments may be run by different people using the same tools or reacting to the same signal. One owner is said only when a paper trail (funding, transfers, transactions signed together, a lookup table one controls) backs it."
    ]
  }
} as const

/** The scanner with the owner's token: moving-together groups too, marked internal. */
export const scanOwner = {
  "behaviour": {
    "public": false,
    "shown": true,
    "unvalidated": false,
    "words": null
  },
  "families": [
    {
      "family": "alt_authority",
      "groups": 1
    },
    {
      "family": "co_signed",
      "groups": 1
    },
    {
      "family": "funding",
      "groups": 1
    },
    {
      "family": "overlap",
      "groups": 1
    },
    {
      "family": "playbook",
      "groups": 1
    },
    {
      "family": "settings",
      "groups": 1
    },
    {
      "family": "timing",
      "groups": 1
    }
  ],
  "filters": {
    "channel": "all",
    "family": null,
    "limit": 24,
    "min_size": 2,
    "offset": 0,
    "sort": "strength",
    "tier": null
  },
  "format": "ownership/2",
  "internal": true,
  "items": [
    {
      "capped": false,
      "claim": "likely one operator: a paper trail joins them",
      "coins": [],
      "coins_bought_together": [
        {
          "mint": "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
          "symbol": "C3"
        }
      ],
      "coins_count": 0,
      "coins_together": 1,
      "core": [
        "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
        "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw"
      ],
      "error_rate": {
        "funded": {
          "strong": {
            "value": null,
            "words": "not yet measured"
          }
        }
      },
      "families": [
        "funding"
      ],
      "id": "da59091e3e72a979",
      "internal": false,
      "kind": "ownership",
      "links": [
        {
          "a": "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
          "about": "one wallet sent the other its first SOL",
          "alternative": "anyone can send a wallet its first SOL: a friend, a payment, a giveaway",
          "b": "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw",
          "base_rate": 1,
          "channel": "ownership",
          "claim": "a paper trail between them",
          "coins": [],
          "coins_count": 0,
          "error_rate": {
            "value": null,
            "words": "not yet measured"
          },
          "evidence": [
            "0909"
          ],
          "family": "funding",
          "found": null,
          "internal": false,
          "method": "funding",
          "path": null,
          "statistic": null,
          "strength": "strong",
          "tier": "paper_trail",
          "txs": [
            "fund-8AQLAv"
          ],
          "type": "funded",
          "via": null,
          "via_checked": null,
          "words": "86V3…SysE sent 8AQL…CKBw its first SOL"
        }
      ],
      "links_shown": 1,
      "members": [
        "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
        "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw"
      ],
      "members_info": [
        {
          "role": "holder",
          "short": "86V3…SysE",
          "sol_in": 0.1,
          "wallet": "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE"
        },
        {
          "role": "holder",
          "short": "8AQL…CKBw",
          "sol_in": 0.1,
          "wallet": "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw"
        }
      ],
      "robustness": 0.0,
      "robustness_words": "rests on one piece of evidence",
      "size": 2,
      "sol_in": 0.2,
      "strength": "strong",
      "tier": "paper_trail",
      "types": [
        "funded"
      ],
      "words": "2 wallets joined by a paper trail: funding (first SOL)"
    },
    {
      "capped": false,
      "claim": "likely one operator: a paper trail joins them",
      "coins": [
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_bought_together": [],
      "coins_count": 1,
      "coins_together": 0,
      "core": [
        "82ZjtKS4W1tZWR1nN4vZG3GLPWsw3cQH7SKF4XfJheYX",
        "7xeSk1y3uibLNKmGvmbdyAVa9MfjNYiTZ2eb19chxKDp"
      ],
      "error_rate": {
        "paid_for": {
          "strong": {
            "value": null,
            "words": "not yet measured"
          }
        }
      },
      "families": [
        "co_signed"
      ],
      "id": "6e3c556db0847478",
      "internal": false,
      "kind": "ownership",
      "links": [
        {
          "a": "7xeSk1y3uibLNKmGvmbdyAVa9MfjNYiTZ2eb19chxKDp",
          "about": "one wallet paid the fee of the other's trade (both signed it)",
          "alternative": "a relayer or a trading service can pay its users' fees",
          "b": "82ZjtKS4W1tZWR1nN4vZG3GLPWsw3cQH7SKF4XfJheYX",
          "base_rate": 1,
          "channel": "ownership",
          "claim": "a paper trail between them",
          "coins": [
            "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
          ],
          "coins_count": 1,
          "error_rate": {
            "value": null,
            "words": "not yet measured"
          },
          "evidence": [
            "abababababababababababababababababababababababababababababababab"
          ],
          "family": "co_signed",
          "found": null,
          "internal": false,
          "method": "fingerprints",
          "path": null,
          "statistic": null,
          "strength": "strong",
          "tier": "paper_trail",
          "txs": [
            "3PTdohQA16PnzauomsW5135epc3KH9XhTHyw3r3KrCzDyKc9ugA9kNqeUjJMuLKwvsAbR6trbAWoJsax8dD7NPoQ"
          ],
          "type": "paid_for",
          "via": null,
          "via_checked": null,
          "words": "7xeS…xKDp paid the fee of 82Zj…heYX's trade (1 wallet uses it)"
        }
      ],
      "links_shown": 1,
      "members": [
        "82ZjtKS4W1tZWR1nN4vZG3GLPWsw3cQH7SKF4XfJheYX",
        "7xeSk1y3uibLNKmGvmbdyAVa9MfjNYiTZ2eb19chxKDp"
      ],
      "members_info": [
        {
          "role": "holder",
          "short": "82Zj…heYX",
          "sol_in": 0.0,
          "wallet": "82ZjtKS4W1tZWR1nN4vZG3GLPWsw3cQH7SKF4XfJheYX"
        },
        {
          "role": "pays_for_others",
          "short": "7xeS…xKDp",
          "sol_in": 0.0,
          "wallet": "7xeSk1y3uibLNKmGvmbdyAVa9MfjNYiTZ2eb19chxKDp"
        }
      ],
      "robustness": 0.0,
      "robustness_words": "rests on one piece of evidence",
      "size": 2,
      "sol_in": 0.0,
      "strength": "strong",
      "tier": "paper_trail",
      "types": [
        "paid_for"
      ],
      "words": "2 wallets joined by a paper trail: transactions signed together, across 1 coin"
    },
    {
      "capped": false,
      "claim": "likely one operator: a paper trail joins them",
      "coins": [
        "21nS9Wz9sUTQ6MkcYUtnN8aSfPA26xJJP7zqshfzCzqc"
      ],
      "coins_bought_together": [],
      "coins_count": 1,
      "coins_together": 0,
      "core": [
        "8NADbpm7TWNhCsGKYZZ9iR89cJvwQvqNuUeXMRtJSKA4",
        "8JEvTXJ6sD5U4n1p7GEERYMPN9ijjs9ZM4ysJ3qhgyqM"
      ],
      "error_rate": {
        "alt_authority": {
          "strong": {
            "value": null,
            "words": "not yet measured"
          }
        }
      },
      "families": [
        "alt_authority"
      ],
      "id": "e9ac46ba73403c1b",
      "internal": false,
      "kind": "ownership",
      "links": [
        {
          "a": "8JEvTXJ6sD5U4n1p7GEERYMPN9ijjs9ZM4ysJ3qhgyqM",
          "about": "one wallet's trades use an address lookup table the other controls",
          "alternative": "a table's owner can share it with others (a bot service does for its users)",
          "b": "8NADbpm7TWNhCsGKYZZ9iR89cJvwQvqNuUeXMRtJSKA4",
          "base_rate": 2,
          "channel": "ownership",
          "claim": "a paper trail between them",
          "coins": [
            "21nS9Wz9sUTQ6MkcYUtnN8aSfPA26xJJP7zqshfzCzqc"
          ],
          "coins_count": 1,
          "error_rate": {
            "value": null,
            "words": "not yet measured"
          },
          "evidence": [
            "cd2c88c9e0b905fd171289a58156fb6a3fee2b4a89787941258e2e308d58efe7",
            "cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd"
          ],
          "family": "alt_authority",
          "found": null,
          "internal": false,
          "method": "fingerprints",
          "path": null,
          "statistic": null,
          "strength": "strong",
          "tier": "paper_trail",
          "txs": [
            "3AyLQUdedxhoviTUtP7QRqMgn3Uq1uoTDRDnskDmkALV3auMVezJoCfYfeBZoY1aH7SWnGinvQtiQVvjYb3K56Kq"
          ],
          "type": "alt_authority",
          "via": "8dqQB2d9phZbmEGMHkrpsvDCawmk7Baf97K9ax4hReSt",
          "via_checked": null,
          "words": "8NAD…SKA4's trades use a lookup table 8JEv…gyqM controls (2 wallets use it)"
        }
      ],
      "links_shown": 1,
      "members": [
        "8NADbpm7TWNhCsGKYZZ9iR89cJvwQvqNuUeXMRtJSKA4",
        "8JEvTXJ6sD5U4n1p7GEERYMPN9ijjs9ZM4ysJ3qhgyqM"
      ],
      "members_info": [
        {
          "role": "holder",
          "short": "8NAD…SKA4",
          "sol_in": 0.0,
          "wallet": "8NADbpm7TWNhCsGKYZZ9iR89cJvwQvqNuUeXMRtJSKA4"
        },
        {
          "role": "holder",
          "short": "8JEv…gyqM",
          "sol_in": 0.0,
          "wallet": "8JEvTXJ6sD5U4n1p7GEERYMPN9ijjs9ZM4ysJ3qhgyqM"
        }
      ],
      "robustness": 0.0,
      "robustness_words": "rests on one piece of evidence",
      "size": 2,
      "sol_in": 0.0,
      "strength": "strong",
      "tier": "paper_trail",
      "types": [
        "alt_authority"
      ],
      "words": "2 wallets joined by a paper trail: a lookup table one of them controls, across 1 coin"
    },
    {
      "capped": false,
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
        "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
        "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
        "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
        "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_bought_together": [
        {
          "mint": "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
          "symbol": "C27"
        },
        {
          "mint": "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
          "symbol": "C24"
        },
        {
          "mint": "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
          "symbol": "C21"
        },
        {
          "mint": "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
          "symbol": "C18"
        },
        {
          "mint": "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
          "symbol": "C15"
        }
      ],
      "coins_count": 10,
      "coins_together": 10,
      "core": [
        "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
        "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
      ],
      "error_rate": {
        "co_entry": {
          "strong": {
            "value": null,
            "words": "not yet measured"
          }
        },
        "co_excite": {
          "moderate": {
            "value": null,
            "words": "not yet measured"
          }
        },
        "rare_overlap": {
          "weak": {
            "value": null,
            "words": "not yet measured"
          }
        },
        "same_playbook": {
          "moderate": {
            "value": null,
            "words": "not yet measured"
          }
        },
        "same_settings": {
          "moderate": {
            "value": null,
            "words": "not yet measured"
          }
        }
      },
      "families": [
        "overlap",
        "playbook",
        "settings",
        "timing"
      ],
      "id": "e0bb88848ed34851",
      "internal": true,
      "kind": "coordination",
      "links": [
        {
          "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
          "about": "both wallets entered the same coins within a few slots of each other, more often than chance allows",
          "alternative": "both may react to the same public signal (a launch, a listing, a post) with fast tools; timing shows coordination, never one owner",
          "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
          "base_rate": null,
          "channel": "coordination",
          "claim": "coordination, not ownership",
          "coins": [
            "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
            "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
            "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
            "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
            "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
            "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
            "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
            "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
            "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
            "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
          ],
          "coins_count": 10,
          "error_rate": {
            "value": null,
            "words": "not yet measured"
          },
          "evidence": [
            "abababababababababababababababababababababababababababababababab"
          ],
          "family": "timing",
          "found": null,
          "internal": true,
          "method": "co_trading",
          "path": null,
          "statistic": {
            "a_first": 0,
            "b_first": 0,
            "delta_slots": 2,
            "expected": 1.5,
            "p": 5.918445352826328e-09,
            "q": 1.1836890705652656e-08,
            "same_slot": 10,
            "shared_coins": 10,
            "stratum": 1,
            "support": 10,
            "survives_any_coin": true
          },
          "strength": "strong",
          "tier": "behaviour",
          "txs": [
            "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
            "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
            "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
            "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
            "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa",
            "4V6mkj6fqXEeE8E5d2cC3HXHLCbw2gAMMzunnuwf6VyDxmmQmA3CkRBWeCwozatRFMfZApscbiRoefBmJgHKqr9B",
            "4nzUg2kjj83Acc2o8MjpUpiA6M3a6VLsJKt9ET7iPyL9KZP1bP3pv2Kk4z5qpLvDUfQbcspp17WKvPxZveM89eho",
            "5CSXJbtFZfXEaXpPCNQVpWJu3ea4GRDxVCMXTPnicfYKR4KzMVvHfy4XeCQzuYCF9KPTTVUzwVaz9g5pyeCnX5Mg",
            "5GvGaEeMfgCVVmJ9SrRJn8Qj3McRi12aQrU8ab9ourqbPKzNGAzzagpQg3qyrDkhdqMi9aEngSgB9zgKtpbLLwbM",
            "5XCKdVpUYcNcKNZog6hwR2JFkgsw2PiL9rarqaEdXzG3EZaW3Y4mo93FKiYzZXtpAqUyFXf9wEsStr4hVraX2en2",
            "5urAAhSQF25GEzmCgWXLNryknZcHQv8hpn8UBnhFKdvkxHVUwFnb5b3SyVWSF7K9xxtjLSqbjJMA3ub4VvVdrBnq",
            "6wjDCfDU6dS9AEoLWt6C3HP59cLrtJotLkbbFLojSGco1ZwqPJJF4maty25VvCpi9WSeYaFFNnjBvnmkZK3Wsvz",
            "7eWinWZemB5wqCXpDxxQ8Gu1QsLVpuaFUJHKuwf9qA8B84YeExRKt28GeiGV2Ps6VkWEibADZmWExv7ahqXEtEC",
            "PvUwSS3HJTSxXNP9QrcaQ2o916c1kQH68xNABiGr64nR69k1KuqtmdjNrGNSBbKaLkqGjcQpoWRNAKXP7BHe1Uc",
            "TBN6r6vV6aWr6tyFXTXDq8xwApj3ngqz8rzUpzG4LbXaKwXBc4pcEQSQdp768htPvmhWwMj345cZRNvpewHYPBs",
            "qhubHWFnAb62vWz5T52CeEKS1WpiAhcmRA1tCZqFgVbqnKSkSY5VhgZZAs6NQZioTDzH3BkNgddCDCcyimN24WQ"
          ],
          "type": "co_entry",
          "via": null,
          "via_checked": null,
          "words": "7por…TeaQ and 7ktZ…iKFh entered 10 of the 10 coins both traded within 2 slots of each other (chance alone: about 1.5; 30 coins read)"
        },
        {
          "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
          "about": "one wallet traded the same coins within a lag of the other (seconds to minutes, not the same moment), in more coins than the coins' own crowds and the wallets' own timing allow",
          "alternative": "both may react, with different delays, to the same signals (a post, an alert, a price move) without acting together",
          "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
          "base_rate": null,
          "channel": "coordination",
          "claim": "coordination, not ownership",
          "coins": [
            "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
            "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
            "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
            "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
            "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
            "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
            "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
            "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
            "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
            "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
          ],
          "coins_count": 10,
          "error_rate": {
            "value": null,
            "words": "not yet measured"
          },
          "evidence": [
            "abababababababababababababababababababababababababababababababab"
          ],
          "family": "timing",
          "found": null,
          "internal": true,
          "method": "excitation",
          "path": null,
          "statistic": {
            "a_first": 0,
            "b_first": 0,
            "delta_slots": 13,
            "expected": 1.03,
            "p": 5.120000000000003e-10,
            "q": 1.0240000000000006e-09,
            "same_slot": 10,
            "shared_coins": 10,
            "stratum": 1,
            "support": 10,
            "survives_any_coin": true
          },
          "strength": "moderate",
          "tier": "behaviour",
          "txs": [
            "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
            "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
            "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
            "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
            "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa",
            "4V6mkj6fqXEeE8E5d2cC3HXHLCbw2gAMMzunnuwf6VyDxmmQmA3CkRBWeCwozatRFMfZApscbiRoefBmJgHKqr9B",
            "4nzUg2kjj83Acc2o8MjpUpiA6M3a6VLsJKt9ET7iPyL9KZP1bP3pv2Kk4z5qpLvDUfQbcspp17WKvPxZveM89eho",
            "5CSXJbtFZfXEaXpPCNQVpWJu3ea4GRDxVCMXTPnicfYKR4KzMVvHfy4XeCQzuYCF9KPTTVUzwVaz9g5pyeCnX5Mg",
            "5GvGaEeMfgCVVmJ9SrRJn8Qj3McRi12aQrU8ab9ourqbPKzNGAzzagpQg3qyrDkhdqMi9aEngSgB9zgKtpbLLwbM",
            "5XCKdVpUYcNcKNZog6hwR2JFkgsw2PiL9rarqaEdXzG3EZaW3Y4mo93FKiYzZXtpAqUyFXf9wEsStr4hVraX2en2",
            "5urAAhSQF25GEzmCgWXLNryknZcHQv8hpn8UBnhFKdvkxHVUwFnb5b3SyVWSF7K9xxtjLSqbjJMA3ub4VvVdrBnq",
            "6wjDCfDU6dS9AEoLWt6C3HP59cLrtJotLkbbFLojSGco1ZwqPJJF4maty25VvCpi9WSeYaFFNnjBvnmkZK3Wsvz",
            "7eWinWZemB5wqCXpDxxQ8Gu1QsLVpuaFUJHKuwf9qA8B84YeExRKt28GeiGV2Ps6VkWEibADZmWExv7ahqXEtEC",
            "PvUwSS3HJTSxXNP9QrcaQ2o916c1kQH68xNABiGr64nR69k1KuqtmdjNrGNSBbKaLkqGjcQpoWRNAKXP7BHe1Uc",
            "TBN6r6vV6aWr6tyFXTXDq8xwApj3ngqz8rzUpzG4LbXaKwXBc4pcEQSQdp768htPvmhWwMj345cZRNvpewHYPBs",
            "qhubHWFnAb62vWz5T52CeEKS1WpiAhcmRA1tCZqFgVbqnKSkSY5VhgZZAs6NQZioTDzH3BkNgddCDCcyimN24WQ"
          ],
          "type": "co_excite",
          "via": null,
          "via_checked": null,
          "words": "7por…TeaQ and 7ktZ…iKFh traded 10 of the 10 coins both traded within 5 s of each other (chance alone: about 1.0; 30 coins read)"
        },
        {
          "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
          "about": "both wallets played the same coins the same uncommon way (entry timing, size, buys, exit timing, gain, share sold), more often than the coins' crowds and their own habits allow",
          "alternative": "the same trading app or strategy, set up the same way by different people",
          "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
          "base_rate": null,
          "channel": "coordination",
          "claim": "coordination, not ownership",
          "coins": [
            "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
            "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
            "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
            "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
            "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
            "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
            "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
            "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
            "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
            "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
          ],
          "coins_count": 10,
          "error_rate": {
            "value": null,
            "words": "not yet measured"
          },
          "evidence": [
            "abababababababababababababababababababababababababababababababab"
          ],
          "family": "playbook",
          "found": null,
          "internal": true,
          "method": "playbooks",
          "path": null,
          "statistic": {
            "a_first": 0,
            "b_first": 0,
            "delta_slots": 0,
            "expected": 4.42,
            "p": 0.00028233890675201026,
            "q": 0.0005646778135040205,
            "same_slot": 0,
            "shared_coins": 10,
            "stratum": 1,
            "support": 10,
            "survives_any_coin": true
          },
          "strength": "moderate",
          "tier": "behaviour",
          "txs": [
            "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
            "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
            "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
            "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
            "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa",
            "4V6mkj6fqXEeE8E5d2cC3HXHLCbw2gAMMzunnuwf6VyDxmmQmA3CkRBWeCwozatRFMfZApscbiRoefBmJgHKqr9B",
            "4nzUg2kjj83Acc2o8MjpUpiA6M3a6VLsJKt9ET7iPyL9KZP1bP3pv2Kk4z5qpLvDUfQbcspp17WKvPxZveM89eho",
            "5CSXJbtFZfXEaXpPCNQVpWJu3ea4GRDxVCMXTPnicfYKR4KzMVvHfy4XeCQzuYCF9KPTTVUzwVaz9g5pyeCnX5Mg",
            "5GvGaEeMfgCVVmJ9SrRJn8Qj3McRi12aQrU8ab9ourqbPKzNGAzzagpQg3qyrDkhdqMi9aEngSgB9zgKtpbLLwbM",
            "5XCKdVpUYcNcKNZog6hwR2JFkgsw2PiL9rarqaEdXzG3EZaW3Y4mo93FKiYzZXtpAqUyFXf9wEsStr4hVraX2en2",
            "5urAAhSQF25GEzmCgWXLNryknZcHQv8hpn8UBnhFKdvkxHVUwFnb5b3SyVWSF7K9xxtjLSqbjJMA3ub4VvVdrBnq",
            "6wjDCfDU6dS9AEoLWt6C3HP59cLrtJotLkbbFLojSGco1ZwqPJJF4maty25VvCpi9WSeYaFFNnjBvnmkZK3Wsvz",
            "7eWinWZemB5wqCXpDxxQ8Gu1QsLVpuaFUJHKuwf9qA8B84YeExRKt28GeiGV2Ps6VkWEibADZmWExv7ahqXEtEC",
            "PvUwSS3HJTSxXNP9QrcaQ2o916c1kQH68xNABiGr64nR69k1KuqtmdjNrGNSBbKaLkqGjcQpoWRNAKXP7BHe1Uc",
            "TBN6r6vV6aWr6tyFXTXDq8xwApj3ngqz8rzUpzG4LbXaKwXBc4pcEQSQdp768htPvmhWwMj345cZRNvpewHYPBs",
            "qhubHWFnAb62vWz5T52CeEKS1WpiAhcmRA1tCZqFgVbqnKSkSY5VhgZZAs6NQZioTDzH3BkNgddCDCcyimN24WQ"
          ],
          "type": "same_playbook",
          "via": null,
          "via_checked": null,
          "words": "7por…TeaQ and 7ktZ…iKFh played 10 of the same coins the same uncommon way"
        },
        {
          "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
          "about": "both wallets' trades were sent with the same uncommon settings (compute limit and price, tip, programs, how token accounts were opened)",
          "alternative": "wallets set up with the same trading software and the same custom settings",
          "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
          "base_rate": 2,
          "channel": "coordination",
          "claim": "coordination, not ownership",
          "coins": [
            "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
          ],
          "coins_count": 1,
          "error_rate": {
            "value": null,
            "words": "not yet measured"
          },
          "evidence": [
            "cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd"
          ],
          "family": "settings",
          "found": null,
          "internal": true,
          "method": "fingerprints",
          "path": null,
          "statistic": null,
          "strength": "moderate",
          "tier": "behaviour",
          "txs": [
            "4fFhrWA3xL89NuPV9wNbvPNZjbHTWa58A3MRTLSTzq9q1XeVxFN9KGGNbyULwym9ZZuS77LbJaZ2wabJXPgckm8q",
            "5gY84bkYamey3eQ9JKyKPeTtS69L42d6CZq6nucCtctWnGLgKMmToKZYrStH6tzfeub3VDqyzQsgJMetTy3j2Ytj"
          ],
          "type": "same_settings",
          "via": null,
          "via_checked": null,
          "words": "7por…TeaQ and 7ktZ…iKFh sent trades with the same uncommon settings (2 wallets use it)"
        },
        {
          "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
          "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
          "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
          "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
          "base_rate": null,
          "channel": "coordination",
          "claim": "coordination, not ownership",
          "coins": [
            "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
            "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
            "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
            "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
            "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
            "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
            "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
            "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
            "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
            "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
          ],
          "coins_count": 10,
          "error_rate": {
            "value": null,
            "words": "not yet measured"
          },
          "evidence": [
            "abababababababababababababababababababababababababababababababab"
          ],
          "family": "overlap",
          "found": null,
          "internal": true,
          "method": "overlap",
          "path": null,
          "statistic": {
            "a_first": 0,
            "b_first": 0,
            "delta_slots": 0,
            "expected": 1.8,
            "p": 0.006978003025527424,
            "q": 0.006978003025527424,
            "same_slot": 0,
            "shared_coins": 10,
            "stratum": 1,
            "support": 10,
            "survives_any_coin": false
          },
          "strength": "weak",
          "tier": "behaviour",
          "txs": [
            "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
            "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
            "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
            "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
            "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa",
            "4V6mkj6fqXEeE8E5d2cC3HXHLCbw2gAMMzunnuwf6VyDxmmQmA3CkRBWeCwozatRFMfZApscbiRoefBmJgHKqr9B",
            "4nzUg2kjj83Acc2o8MjpUpiA6M3a6VLsJKt9ET7iPyL9KZP1bP3pv2Kk4z5qpLvDUfQbcspp17WKvPxZveM89eho",
            "5CSXJbtFZfXEaXpPCNQVpWJu3ea4GRDxVCMXTPnicfYKR4KzMVvHfy4XeCQzuYCF9KPTTVUzwVaz9g5pyeCnX5Mg",
            "5GvGaEeMfgCVVmJ9SrRJn8Qj3McRi12aQrU8ab9ourqbPKzNGAzzagpQg3qyrDkhdqMi9aEngSgB9zgKtpbLLwbM",
            "5XCKdVpUYcNcKNZog6hwR2JFkgsw2PiL9rarqaEdXzG3EZaW3Y4mo93FKiYzZXtpAqUyFXf9wEsStr4hVraX2en2",
            "5urAAhSQF25GEzmCgWXLNryknZcHQv8hpn8UBnhFKdvkxHVUwFnb5b3SyVWSF7K9xxtjLSqbjJMA3ub4VvVdrBnq",
            "6wjDCfDU6dS9AEoLWt6C3HP59cLrtJotLkbbFLojSGco1ZwqPJJF4maty25VvCpi9WSeYaFFNnjBvnmkZK3Wsvz",
            "7eWinWZemB5wqCXpDxxQ8Gu1QsLVpuaFUJHKuwf9qA8B84YeExRKt28GeiGV2Ps6VkWEibADZmWExv7ahqXEtEC",
            "PvUwSS3HJTSxXNP9QrcaQ2o916c1kQH68xNABiGr64nR69k1KuqtmdjNrGNSBbKaLkqGjcQpoWRNAKXP7BHe1Uc",
            "TBN6r6vV6aWr6tyFXTXDq8xwApj3ngqz8rzUpzG4LbXaKwXBc4pcEQSQdp768htPvmhWwMj345cZRNvpewHYPBs",
            "qhubHWFnAb62vWz5T52CeEKS1WpiAhcmRA1tCZqFgVbqnKSkSY5VhgZZAs6NQZioTDzH3BkNgddCDCcyimN24WQ"
          ],
          "type": "rare_overlap",
          "via": null,
          "via_checked": null,
          "words": "7por…TeaQ and 7ktZ…iKFh both traded 10 uncommon coins over 2 days (the rarest traded by 8 wallets)"
        }
      ],
      "links_shown": 5,
      "members": [
        "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
        "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
      ],
      "members_info": [
        {
          "role": "holder",
          "short": "7por…TeaQ",
          "sol_in": 1.0,
          "wallet": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ"
        },
        {
          "role": "holder",
          "short": "7ktZ…iKFh",
          "sol_in": 1.0,
          "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
        }
      ],
      "robustness": 1.0,
      "robustness_words": "holds with any one piece of its evidence left out",
      "size": 2,
      "sol_in": 2.0,
      "strength": "strong",
      "tier": "behaviour",
      "types": [
        "co_entry",
        "co_excite",
        "rare_overlap",
        "same_playbook",
        "same_settings"
      ],
      "words": "2 wallets moving together: trading the same uncommon coins, playing coins the same way, the same uncommon trade settings and entering or selling the same coins within moments, across 10 coins (coordination, not ownership)"
    }
  ],
  "kind": "scan",
  "run": {
    "built_at": "2026-12-20T12:00:00Z",
    "coins": 30,
    "from": "2026-12-06T12:00:00Z",
    "id": 1,
    "method": "ownership/2.1",
    "to": "2026-12-20T12:00:00Z",
    "wallets": 30
  },
  "sources": [
    "solana"
  ],
  "total": 4,
  "words": {
    "headline": "4 groups match in the latest run: 3 joined by a paper trail, 1 moving together (coordination, not ownership).",
    "notes": [
      "Groups are listed by the strength of their evidence (transactions signed together, then other paper trails, then moving together; then strength, robustness, size and coins bought together): an order of evidence, never a judgement of the wallets.",
      "Moving together is coordination, not ownership: wallets that act at the same moments may be run by different people using the same tools or reacting to the same signal. One owner is said only when a paper trail (funding, transfers, transactions signed together, a lookup table one controls) backs it."
    ]
  }
} as const

/** The scanner for a holder with holders_see_unvalidated on: moving-together groups marked unvalidated. */
export const scanUnvalidated = {
  "behaviour": {
    "public": false,
    "shown": true,
    "unvalidated": true,
    "words": null
  },
  "families": [
    {
      "family": "alt_authority",
      "groups": 1
    },
    {
      "family": "co_signed",
      "groups": 1
    },
    {
      "family": "funding",
      "groups": 1
    },
    {
      "family": "overlap",
      "groups": 1
    },
    {
      "family": "playbook",
      "groups": 1
    },
    {
      "family": "settings",
      "groups": 1
    },
    {
      "family": "timing",
      "groups": 1
    }
  ],
  "filters": {
    "channel": "all",
    "family": null,
    "limit": 24,
    "min_size": 2,
    "offset": 0,
    "sort": "strength",
    "tier": null
  },
  "format": "ownership/2",
  "internal": false,
  "items": [
    {
      "capped": false,
      "claim": "likely one operator: a paper trail joins them",
      "coins": [],
      "coins_bought_together": [
        {
          "mint": "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
          "symbol": "C3"
        }
      ],
      "coins_count": 0,
      "coins_together": 1,
      "core": [
        "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
        "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw"
      ],
      "error_rate": {
        "funded": {
          "strong": {
            "value": null,
            "words": "not yet measured"
          }
        }
      },
      "families": [
        "funding"
      ],
      "id": "da59091e3e72a979",
      "internal": false,
      "kind": "ownership",
      "links": [
        {
          "a": "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
          "about": "one wallet sent the other its first SOL",
          "alternative": "anyone can send a wallet its first SOL: a friend, a payment, a giveaway",
          "b": "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw",
          "base_rate": 1,
          "channel": "ownership",
          "claim": "a paper trail between them",
          "coins": [],
          "coins_count": 0,
          "error_rate": {
            "value": null,
            "words": "not yet measured"
          },
          "evidence": [
            "0909"
          ],
          "family": "funding",
          "found": null,
          "internal": false,
          "method": "funding",
          "path": null,
          "statistic": null,
          "strength": "strong",
          "tier": "paper_trail",
          "txs": [
            "fund-8AQLAv"
          ],
          "type": "funded",
          "via": null,
          "via_checked": null,
          "words": "86V3…SysE sent 8AQL…CKBw its first SOL"
        }
      ],
      "links_shown": 1,
      "members": [
        "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
        "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw"
      ],
      "members_info": [
        {
          "role": "holder",
          "short": "86V3…SysE",
          "sol_in": 0.1,
          "wallet": "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE"
        },
        {
          "role": "holder",
          "short": "8AQL…CKBw",
          "sol_in": 0.1,
          "wallet": "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw"
        }
      ],
      "robustness": 0.0,
      "robustness_words": "rests on one piece of evidence",
      "size": 2,
      "sol_in": 0.2,
      "strength": "strong",
      "tier": "paper_trail",
      "types": [
        "funded"
      ],
      "words": "2 wallets joined by a paper trail: funding (first SOL)"
    },
    {
      "capped": false,
      "claim": "likely one operator: a paper trail joins them",
      "coins": [
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_bought_together": [],
      "coins_count": 1,
      "coins_together": 0,
      "core": [
        "82ZjtKS4W1tZWR1nN4vZG3GLPWsw3cQH7SKF4XfJheYX",
        "7xeSk1y3uibLNKmGvmbdyAVa9MfjNYiTZ2eb19chxKDp"
      ],
      "error_rate": {
        "paid_for": {
          "strong": {
            "value": null,
            "words": "not yet measured"
          }
        }
      },
      "families": [
        "co_signed"
      ],
      "id": "6e3c556db0847478",
      "internal": false,
      "kind": "ownership",
      "links": [
        {
          "a": "7xeSk1y3uibLNKmGvmbdyAVa9MfjNYiTZ2eb19chxKDp",
          "about": "one wallet paid the fee of the other's trade (both signed it)",
          "alternative": "a relayer or a trading service can pay its users' fees",
          "b": "82ZjtKS4W1tZWR1nN4vZG3GLPWsw3cQH7SKF4XfJheYX",
          "base_rate": 1,
          "channel": "ownership",
          "claim": "a paper trail between them",
          "coins": [
            "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
          ],
          "coins_count": 1,
          "error_rate": {
            "value": null,
            "words": "not yet measured"
          },
          "evidence": [
            "abababababababababababababababababababababababababababababababab"
          ],
          "family": "co_signed",
          "found": null,
          "internal": false,
          "method": "fingerprints",
          "path": null,
          "statistic": null,
          "strength": "strong",
          "tier": "paper_trail",
          "txs": [
            "3PTdohQA16PnzauomsW5135epc3KH9XhTHyw3r3KrCzDyKc9ugA9kNqeUjJMuLKwvsAbR6trbAWoJsax8dD7NPoQ"
          ],
          "type": "paid_for",
          "via": null,
          "via_checked": null,
          "words": "7xeS…xKDp paid the fee of 82Zj…heYX's trade (1 wallet uses it)"
        }
      ],
      "links_shown": 1,
      "members": [
        "82ZjtKS4W1tZWR1nN4vZG3GLPWsw3cQH7SKF4XfJheYX",
        "7xeSk1y3uibLNKmGvmbdyAVa9MfjNYiTZ2eb19chxKDp"
      ],
      "members_info": [
        {
          "role": "holder",
          "short": "82Zj…heYX",
          "sol_in": 0.0,
          "wallet": "82ZjtKS4W1tZWR1nN4vZG3GLPWsw3cQH7SKF4XfJheYX"
        },
        {
          "role": "pays_for_others",
          "short": "7xeS…xKDp",
          "sol_in": 0.0,
          "wallet": "7xeSk1y3uibLNKmGvmbdyAVa9MfjNYiTZ2eb19chxKDp"
        }
      ],
      "robustness": 0.0,
      "robustness_words": "rests on one piece of evidence",
      "size": 2,
      "sol_in": 0.0,
      "strength": "strong",
      "tier": "paper_trail",
      "types": [
        "paid_for"
      ],
      "words": "2 wallets joined by a paper trail: transactions signed together, across 1 coin"
    },
    {
      "capped": false,
      "claim": "likely one operator: a paper trail joins them",
      "coins": [
        "21nS9Wz9sUTQ6MkcYUtnN8aSfPA26xJJP7zqshfzCzqc"
      ],
      "coins_bought_together": [],
      "coins_count": 1,
      "coins_together": 0,
      "core": [
        "8NADbpm7TWNhCsGKYZZ9iR89cJvwQvqNuUeXMRtJSKA4",
        "8JEvTXJ6sD5U4n1p7GEERYMPN9ijjs9ZM4ysJ3qhgyqM"
      ],
      "error_rate": {
        "alt_authority": {
          "strong": {
            "value": null,
            "words": "not yet measured"
          }
        }
      },
      "families": [
        "alt_authority"
      ],
      "id": "e9ac46ba73403c1b",
      "internal": false,
      "kind": "ownership",
      "links": [
        {
          "a": "8JEvTXJ6sD5U4n1p7GEERYMPN9ijjs9ZM4ysJ3qhgyqM",
          "about": "one wallet's trades use an address lookup table the other controls",
          "alternative": "a table's owner can share it with others (a bot service does for its users)",
          "b": "8NADbpm7TWNhCsGKYZZ9iR89cJvwQvqNuUeXMRtJSKA4",
          "base_rate": 2,
          "channel": "ownership",
          "claim": "a paper trail between them",
          "coins": [
            "21nS9Wz9sUTQ6MkcYUtnN8aSfPA26xJJP7zqshfzCzqc"
          ],
          "coins_count": 1,
          "error_rate": {
            "value": null,
            "words": "not yet measured"
          },
          "evidence": [
            "cd2c88c9e0b905fd171289a58156fb6a3fee2b4a89787941258e2e308d58efe7",
            "cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd"
          ],
          "family": "alt_authority",
          "found": null,
          "internal": false,
          "method": "fingerprints",
          "path": null,
          "statistic": null,
          "strength": "strong",
          "tier": "paper_trail",
          "txs": [
            "3AyLQUdedxhoviTUtP7QRqMgn3Uq1uoTDRDnskDmkALV3auMVezJoCfYfeBZoY1aH7SWnGinvQtiQVvjYb3K56Kq"
          ],
          "type": "alt_authority",
          "via": "8dqQB2d9phZbmEGMHkrpsvDCawmk7Baf97K9ax4hReSt",
          "via_checked": null,
          "words": "8NAD…SKA4's trades use a lookup table 8JEv…gyqM controls (2 wallets use it)"
        }
      ],
      "links_shown": 1,
      "members": [
        "8NADbpm7TWNhCsGKYZZ9iR89cJvwQvqNuUeXMRtJSKA4",
        "8JEvTXJ6sD5U4n1p7GEERYMPN9ijjs9ZM4ysJ3qhgyqM"
      ],
      "members_info": [
        {
          "role": "holder",
          "short": "8NAD…SKA4",
          "sol_in": 0.0,
          "wallet": "8NADbpm7TWNhCsGKYZZ9iR89cJvwQvqNuUeXMRtJSKA4"
        },
        {
          "role": "holder",
          "short": "8JEv…gyqM",
          "sol_in": 0.0,
          "wallet": "8JEvTXJ6sD5U4n1p7GEERYMPN9ijjs9ZM4ysJ3qhgyqM"
        }
      ],
      "robustness": 0.0,
      "robustness_words": "rests on one piece of evidence",
      "size": 2,
      "sol_in": 0.0,
      "strength": "strong",
      "tier": "paper_trail",
      "types": [
        "alt_authority"
      ],
      "words": "2 wallets joined by a paper trail: a lookup table one of them controls, across 1 coin"
    },
    {
      "capped": false,
      "claim": "coordination, not ownership",
      "coins": [
        "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
        "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
        "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
        "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
        "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
        "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
        "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
        "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
        "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
        "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
      ],
      "coins_bought_together": [
        {
          "mint": "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
          "symbol": "C27"
        },
        {
          "mint": "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
          "symbol": "C24"
        },
        {
          "mint": "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
          "symbol": "C21"
        },
        {
          "mint": "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
          "symbol": "C18"
        },
        {
          "mint": "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
          "symbol": "C15"
        }
      ],
      "coins_count": 10,
      "coins_together": 10,
      "core": [
        "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
        "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
      ],
      "error_rate": {
        "co_entry": {
          "strong": {
            "value": null,
            "words": "not yet measured"
          }
        },
        "co_excite": {
          "moderate": {
            "value": null,
            "words": "not yet measured"
          }
        },
        "rare_overlap": {
          "weak": {
            "value": null,
            "words": "not yet measured"
          }
        },
        "same_playbook": {
          "moderate": {
            "value": null,
            "words": "not yet measured"
          }
        },
        "same_settings": {
          "moderate": {
            "value": null,
            "words": "not yet measured"
          }
        }
      },
      "families": [
        "overlap",
        "playbook",
        "settings",
        "timing"
      ],
      "id": "e0bb88848ed34851",
      "internal": false,
      "kind": "coordination",
      "links": [
        {
          "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
          "about": "both wallets entered the same coins within a few slots of each other, more often than chance allows",
          "alternative": "both may react to the same public signal (a launch, a listing, a post) with fast tools; timing shows coordination, never one owner",
          "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
          "base_rate": null,
          "channel": "coordination",
          "claim": "coordination, not ownership",
          "coins": [
            "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
            "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
            "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
            "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
            "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
            "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
            "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
            "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
            "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
            "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
          ],
          "coins_count": 10,
          "error_rate": {
            "value": null,
            "words": "not yet measured"
          },
          "evidence": [
            "abababababababababababababababababababababababababababababababab"
          ],
          "family": "timing",
          "found": null,
          "internal": false,
          "method": "co_trading",
          "path": null,
          "statistic": {
            "a_first": 0,
            "b_first": 0,
            "delta_slots": 2,
            "expected": 1.5,
            "p": 5.918445352826328e-09,
            "q": 1.1836890705652656e-08,
            "same_slot": 10,
            "shared_coins": 10,
            "stratum": 1,
            "support": 10,
            "survives_any_coin": true
          },
          "strength": "strong",
          "tier": "behaviour",
          "txs": [
            "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
            "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
            "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
            "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
            "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
          ],
          "type": "co_entry",
          "unvalidated": true,
          "via": null,
          "via_checked": null,
          "words": "7por…TeaQ and 7ktZ…iKFh entered 10 of the 10 coins both traded within 2 slots of each other (chance alone: about 1.5; 30 coins read)"
        },
        {
          "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
          "about": "one wallet traded the same coins within a lag of the other (seconds to minutes, not the same moment), in more coins than the coins' own crowds and the wallets' own timing allow",
          "alternative": "both may react, with different delays, to the same signals (a post, an alert, a price move) without acting together",
          "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
          "base_rate": null,
          "channel": "coordination",
          "claim": "coordination, not ownership",
          "coins": [
            "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
            "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
            "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
            "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
            "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
            "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
            "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
            "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
            "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
            "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
          ],
          "coins_count": 10,
          "error_rate": {
            "value": null,
            "words": "not yet measured"
          },
          "evidence": [
            "abababababababababababababababababababababababababababababababab"
          ],
          "family": "timing",
          "found": null,
          "internal": false,
          "method": "excitation",
          "path": null,
          "statistic": {
            "a_first": 0,
            "b_first": 0,
            "delta_slots": 13,
            "expected": 1.03,
            "p": 5.120000000000003e-10,
            "q": 1.0240000000000006e-09,
            "same_slot": 10,
            "shared_coins": 10,
            "stratum": 1,
            "support": 10,
            "survives_any_coin": true
          },
          "strength": "moderate",
          "tier": "behaviour",
          "txs": [
            "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
            "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
            "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
            "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
            "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
          ],
          "type": "co_excite",
          "unvalidated": true,
          "via": null,
          "via_checked": null,
          "words": "7por…TeaQ and 7ktZ…iKFh traded 10 of the 10 coins both traded within 5 s of each other (chance alone: about 1.0; 30 coins read)"
        },
        {
          "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
          "about": "both wallets played the same coins the same uncommon way (entry timing, size, buys, exit timing, gain, share sold), more often than the coins' crowds and their own habits allow",
          "alternative": "the same trading app or strategy, set up the same way by different people",
          "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
          "base_rate": null,
          "channel": "coordination",
          "claim": "coordination, not ownership",
          "coins": [
            "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
            "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
            "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
            "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
            "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
            "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
            "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
            "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
            "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
            "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
          ],
          "coins_count": 10,
          "error_rate": {
            "value": null,
            "words": "not yet measured"
          },
          "evidence": [
            "abababababababababababababababababababababababababababababababab"
          ],
          "family": "playbook",
          "found": null,
          "internal": false,
          "method": "playbooks",
          "path": null,
          "statistic": {
            "a_first": 0,
            "b_first": 0,
            "delta_slots": 0,
            "expected": 4.42,
            "p": 0.00028233890675201026,
            "q": 0.0005646778135040205,
            "same_slot": 0,
            "shared_coins": 10,
            "stratum": 1,
            "support": 10,
            "survives_any_coin": true
          },
          "strength": "moderate",
          "tier": "behaviour",
          "txs": [
            "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
            "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
            "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
            "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
            "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
          ],
          "type": "same_playbook",
          "unvalidated": true,
          "via": null,
          "via_checked": null,
          "words": "7por…TeaQ and 7ktZ…iKFh played 10 of the same coins the same uncommon way"
        },
        {
          "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
          "about": "both wallets' trades were sent with the same uncommon settings (compute limit and price, tip, programs, how token accounts were opened)",
          "alternative": "wallets set up with the same trading software and the same custom settings",
          "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
          "base_rate": 2,
          "channel": "coordination",
          "claim": "coordination, not ownership",
          "coins": [
            "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
          ],
          "coins_count": 1,
          "error_rate": {
            "value": null,
            "words": "not yet measured"
          },
          "evidence": [
            "cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd"
          ],
          "family": "settings",
          "found": null,
          "internal": false,
          "method": "fingerprints",
          "path": null,
          "statistic": null,
          "strength": "moderate",
          "tier": "behaviour",
          "txs": [
            "4fFhrWA3xL89NuPV9wNbvPNZjbHTWa58A3MRTLSTzq9q1XeVxFN9KGGNbyULwym9ZZuS77LbJaZ2wabJXPgckm8q",
            "5gY84bkYamey3eQ9JKyKPeTtS69L42d6CZq6nucCtctWnGLgKMmToKZYrStH6tzfeub3VDqyzQsgJMetTy3j2Ytj"
          ],
          "type": "same_settings",
          "unvalidated": true,
          "via": null,
          "via_checked": null,
          "words": "7por…TeaQ and 7ktZ…iKFh sent trades with the same uncommon settings (2 wallets use it)"
        },
        {
          "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
          "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
          "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
          "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
          "base_rate": null,
          "channel": "coordination",
          "claim": "coordination, not ownership",
          "coins": [
            "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
            "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
            "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
            "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
            "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
            "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
            "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
            "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
            "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
            "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
          ],
          "coins_count": 10,
          "error_rate": {
            "value": null,
            "words": "not yet measured"
          },
          "evidence": [
            "abababababababababababababababababababababababababababababababab"
          ],
          "family": "overlap",
          "found": null,
          "internal": false,
          "method": "overlap",
          "path": null,
          "statistic": {
            "a_first": 0,
            "b_first": 0,
            "delta_slots": 0,
            "expected": 1.8,
            "p": 0.006978003025527424,
            "q": 0.006978003025527424,
            "same_slot": 0,
            "shared_coins": 10,
            "stratum": 1,
            "support": 10,
            "survives_any_coin": false
          },
          "strength": "weak",
          "tier": "behaviour",
          "txs": [
            "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
            "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
            "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
            "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
            "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
          ],
          "type": "rare_overlap",
          "unvalidated": true,
          "via": null,
          "via_checked": null,
          "words": "7por…TeaQ and 7ktZ…iKFh both traded 10 uncommon coins over 2 days (the rarest traded by 8 wallets)"
        }
      ],
      "links_shown": 5,
      "members": [
        "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
        "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
      ],
      "members_info": [
        {
          "role": "holder",
          "short": "7por…TeaQ",
          "sol_in": 1.0,
          "wallet": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ"
        },
        {
          "role": "holder",
          "short": "7ktZ…iKFh",
          "sol_in": 1.0,
          "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
        }
      ],
      "robustness": 1.0,
      "robustness_words": "holds with any one piece of its evidence left out",
      "size": 2,
      "sol_in": 2.0,
      "strength": "strong",
      "tier": "behaviour",
      "types": [
        "co_entry",
        "co_excite",
        "rare_overlap",
        "same_playbook",
        "same_settings"
      ],
      "unvalidated": true,
      "words": "2 wallets moving together: trading the same uncommon coins, playing coins the same way, the same uncommon trade settings and entering or selling the same coins within moments, across 10 coins (coordination, not ownership)"
    }
  ],
  "kind": "scan",
  "run": {
    "built_at": "2026-12-20T12:00:00Z",
    "coins": 30,
    "from": "2026-12-06T12:00:00Z",
    "id": 1,
    "method": "ownership/2.1",
    "to": "2026-12-20T12:00:00Z",
    "wallets": 30
  },
  "sources": [
    "solana"
  ],
  "total": 4,
  "words": {
    "headline": "4 groups match in the latest run: 3 joined by a paper trail, 1 moving together (coordination, not ownership).",
    "notes": [
      "Coordination marked \"not yet validated\" is shown before the validation report has measured it, at the owner's choice: its error rate isn't known yet, and some of it may be chance or a shared tool rather than coordination.",
      "Groups are listed by the strength of their evidence (transactions signed together, then other paper trails, then moving together; then strength, robustness, size and coins bought together): an order of evidence, never a judgement of the wallets.",
      "Moving together is coordination, not ownership: wallets that act at the same moments may be run by different people using the same tools or reacting to the same signal. One owner is said only when a paper trail (funding, transfers, transactions signed together, a lookup table one controls) backs it."
    ]
  }
} as const

/** A and B's paper-trail group: its members and the coins they bought early together. */
export const groupPaperTrail = {
  "behaviour": {
    "public": false,
    "shown": false,
    "unvalidated": false,
    "words": "Behavioural findings (wallets moving together) are being validated and aren't shown yet: they appear only once a published validation shows they are right at least 90% of the time with two independent kinds of evidence. Until then this page shows coverage, roles, trading facts and paper-trail links only."
  },
  "coins": [
    {
      "graduated_at": "2026-12-19T08:00:00Z",
      "members": [
        {
          "first_s": 320.0,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE"
        },
        {
          "first_s": 600.0,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw"
        }
      ],
      "mint": "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
      "symbol": "C3"
    }
  ],
  "coverage": {
    "words": "From graduates' early windows the brain read in the last 60 days (each pool's first minutes and each bonding curve's last minutes); trading outside them isn't seen."
  },
  "format": "ownership/2",
  "group": {
    "capped": false,
    "claim": "likely one operator: a paper trail joins them",
    "coins": [],
    "coins_count": 0,
    "coins_together": 1,
    "core": [
      "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
      "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw"
    ],
    "error_rate": {
      "funded": {
        "strong": {
          "value": null,
          "words": "not yet measured"
        }
      }
    },
    "families": [
      "funding"
    ],
    "id": "da59091e3e72a979",
    "internal": false,
    "kind": "ownership",
    "links": [
      {
        "a": "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
        "about": "one wallet sent the other its first SOL",
        "alternative": "anyone can send a wallet its first SOL: a friend, a payment, a giveaway",
        "b": "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw",
        "base_rate": 1,
        "channel": "ownership",
        "claim": "a paper trail between them",
        "coins": [],
        "coins_count": 0,
        "error_rate": {
          "value": null,
          "words": "not yet measured"
        },
        "evidence": [
          "0909"
        ],
        "family": "funding",
        "found": null,
        "internal": false,
        "method": "funding",
        "path": null,
        "statistic": null,
        "strength": "strong",
        "tier": "paper_trail",
        "txs": [
          "fund-8AQLAv"
        ],
        "type": "funded",
        "via": null,
        "via_checked": null,
        "words": "86V3…SysE sent 8AQL…CKBw its first SOL"
      }
    ],
    "links_shown": 1,
    "members": [
      "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE",
      "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw"
    ],
    "robustness": 0.0,
    "robustness_words": "rests on one piece of evidence",
    "size": 2,
    "sol_in": 0.2,
    "strength": "strong",
    "tier": "paper_trail",
    "types": [
      "funded"
    ],
    "words": "2 wallets joined by a paper trail: funding (first SOL)"
  },
  "internal": false,
  "kind": "group",
  "members_info": [
    {
      "coins": 1,
      "first_s": 320.0,
      "role": "holder",
      "short": "86V3…SysE",
      "sol_in": 0.1,
      "wallet": "86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE"
    },
    {
      "coins": 1,
      "first_s": 600.0,
      "role": "holder",
      "short": "8AQL…CKBw",
      "sol_in": 0.1,
      "wallet": "8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw"
    }
  ],
  "run": {
    "built_at": "2026-12-20T12:00:00Z",
    "coins": 30,
    "from": "2026-12-06T12:00:00Z",
    "id": 1,
    "method": "ownership/2.1",
    "to": "2026-12-20T12:00:00Z",
    "wallets": 30
  },
  "sources": [
    "solana"
  ],
  "words": {
    "headline": "2 wallets joined by a paper trail (strong); at least two of them were among the early buyers of 1 graduate in the last 60 days read.",
    "notes": [
      "Behavioural findings (wallets moving together) are being validated and aren't shown yet: they appear only once a published validation shows they are right at least 90% of the time with two independent kinds of evidence. Until then this page shows coverage, roles, trading facts and paper-trail links only.",
      "Moving together is coordination, not ownership: wallets that act at the same moments may be run by different people using the same tools or reacting to the same signal. One owner is said only when a paper trail (funding, transfers, transactions signed together, a lookup table one controls) backs it."
    ]
  }
} as const

/** X and Y's moving-together group with the owner's token (internal). */
export const groupOwner = {
  "behaviour": {
    "public": false,
    "shown": true,
    "unvalidated": false,
    "words": null
  },
  "coins": [
    {
      "graduated_at": "2026-12-20T08:00:00Z",
      "members": [
        {
          "first_s": 479.6,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
        },
        {
          "first_s": 479.6,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ"
        }
      ],
      "mint": "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
      "symbol": "C27"
    },
    {
      "graduated_at": "2026-12-20T05:00:00Z",
      "members": [
        {
          "first_s": 435.2,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
        },
        {
          "first_s": 435.2,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ"
        }
      ],
      "mint": "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
      "symbol": "C24"
    },
    {
      "graduated_at": "2026-12-20T02:00:00Z",
      "members": [
        {
          "first_s": 390.8,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
        },
        {
          "first_s": 390.8,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ"
        }
      ],
      "mint": "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
      "symbol": "C21"
    },
    {
      "graduated_at": "2026-12-19T23:00:00Z",
      "members": [
        {
          "first_s": 346.4,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
        },
        {
          "first_s": 346.4,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ"
        }
      ],
      "mint": "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
      "symbol": "C18"
    },
    {
      "graduated_at": "2026-12-19T20:00:00Z",
      "members": [
        {
          "first_s": 302.0,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
        },
        {
          "first_s": 302.0,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ"
        }
      ],
      "mint": "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
      "symbol": "C15"
    },
    {
      "graduated_at": "2026-12-19T17:00:00Z",
      "members": [
        {
          "first_s": 257.6,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
        },
        {
          "first_s": 257.6,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ"
        }
      ],
      "mint": "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
      "symbol": "C12"
    },
    {
      "graduated_at": "2026-12-19T14:00:00Z",
      "members": [
        {
          "first_s": 213.2,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
        },
        {
          "first_s": 213.2,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ"
        }
      ],
      "mint": "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
      "symbol": "C9"
    },
    {
      "graduated_at": "2026-12-19T11:00:00Z",
      "members": [
        {
          "first_s": 168.8,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
        },
        {
          "first_s": 168.8,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ"
        }
      ],
      "mint": "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
      "symbol": "C6"
    },
    {
      "graduated_at": "2026-12-19T08:00:00Z",
      "members": [
        {
          "first_s": 124.4,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
        },
        {
          "first_s": 124.4,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ"
        }
      ],
      "mint": "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
      "symbol": "C3"
    },
    {
      "graduated_at": "2026-12-19T05:00:00Z",
      "members": [
        {
          "first_s": 80.0,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
        },
        {
          "first_s": 80.0,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ"
        }
      ],
      "mint": "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5",
      "symbol": "C0"
    }
  ],
  "coverage": {
    "words": "From graduates' early windows the brain read in the last 60 days (each pool's first minutes and each bonding curve's last minutes); trading outside them isn't seen."
  },
  "format": "ownership/2",
  "group": {
    "capped": false,
    "claim": "coordination, not ownership",
    "coins": [
      "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
      "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
      "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
      "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
      "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
      "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
      "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
      "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
      "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
      "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
    ],
    "coins_count": 10,
    "coins_together": 10,
    "core": [
      "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
      "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
    ],
    "error_rate": {
      "co_entry": {
        "strong": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "co_excite": {
        "moderate": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "rare_overlap": {
        "weak": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "same_playbook": {
        "moderate": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "same_settings": {
        "moderate": {
          "value": null,
          "words": "not yet measured"
        }
      }
    },
    "families": [
      "overlap",
      "playbook",
      "settings",
      "timing"
    ],
    "id": "e0bb88848ed34851",
    "internal": true,
    "kind": "coordination",
    "links": [
      {
        "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
        "about": "both wallets entered the same coins within a few slots of each other, more often than chance allows",
        "alternative": "both may react to the same public signal (a launch, a listing, a post) with fast tools; timing shows coordination, never one owner",
        "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
        "base_rate": null,
        "channel": "coordination",
        "claim": "coordination, not ownership",
        "coins": [
          "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
          "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
          "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
          "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
          "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
          "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
          "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
          "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
          "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
          "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
        ],
        "coins_count": 10,
        "error_rate": {
          "value": null,
          "words": "not yet measured"
        },
        "evidence": [
          "abababababababababababababababababababababababababababababababab"
        ],
        "family": "timing",
        "found": null,
        "internal": true,
        "method": "co_trading",
        "path": null,
        "statistic": {
          "a_first": 0,
          "b_first": 0,
          "delta_slots": 2,
          "expected": 1.5,
          "p": 5.918445352826328e-09,
          "q": 1.1836890705652656e-08,
          "same_slot": 10,
          "shared_coins": 10,
          "stratum": 1,
          "support": 10,
          "survives_any_coin": true
        },
        "strength": "strong",
        "tier": "behaviour",
        "txs": [
          "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
          "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
          "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
          "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
          "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa",
          "4V6mkj6fqXEeE8E5d2cC3HXHLCbw2gAMMzunnuwf6VyDxmmQmA3CkRBWeCwozatRFMfZApscbiRoefBmJgHKqr9B",
          "4nzUg2kjj83Acc2o8MjpUpiA6M3a6VLsJKt9ET7iPyL9KZP1bP3pv2Kk4z5qpLvDUfQbcspp17WKvPxZveM89eho",
          "5CSXJbtFZfXEaXpPCNQVpWJu3ea4GRDxVCMXTPnicfYKR4KzMVvHfy4XeCQzuYCF9KPTTVUzwVaz9g5pyeCnX5Mg",
          "5GvGaEeMfgCVVmJ9SrRJn8Qj3McRi12aQrU8ab9ourqbPKzNGAzzagpQg3qyrDkhdqMi9aEngSgB9zgKtpbLLwbM",
          "5XCKdVpUYcNcKNZog6hwR2JFkgsw2PiL9rarqaEdXzG3EZaW3Y4mo93FKiYzZXtpAqUyFXf9wEsStr4hVraX2en2",
          "5urAAhSQF25GEzmCgWXLNryknZcHQv8hpn8UBnhFKdvkxHVUwFnb5b3SyVWSF7K9xxtjLSqbjJMA3ub4VvVdrBnq",
          "6wjDCfDU6dS9AEoLWt6C3HP59cLrtJotLkbbFLojSGco1ZwqPJJF4maty25VvCpi9WSeYaFFNnjBvnmkZK3Wsvz",
          "7eWinWZemB5wqCXpDxxQ8Gu1QsLVpuaFUJHKuwf9qA8B84YeExRKt28GeiGV2Ps6VkWEibADZmWExv7ahqXEtEC",
          "PvUwSS3HJTSxXNP9QrcaQ2o916c1kQH68xNABiGr64nR69k1KuqtmdjNrGNSBbKaLkqGjcQpoWRNAKXP7BHe1Uc",
          "TBN6r6vV6aWr6tyFXTXDq8xwApj3ngqz8rzUpzG4LbXaKwXBc4pcEQSQdp768htPvmhWwMj345cZRNvpewHYPBs",
          "qhubHWFnAb62vWz5T52CeEKS1WpiAhcmRA1tCZqFgVbqnKSkSY5VhgZZAs6NQZioTDzH3BkNgddCDCcyimN24WQ"
        ],
        "type": "co_entry",
        "via": null,
        "via_checked": null,
        "words": "7por…TeaQ and 7ktZ…iKFh entered 10 of the 10 coins both traded within 2 slots of each other (chance alone: about 1.5; 30 coins read)"
      },
      {
        "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
        "about": "one wallet traded the same coins within a lag of the other (seconds to minutes, not the same moment), in more coins than the coins' own crowds and the wallets' own timing allow",
        "alternative": "both may react, with different delays, to the same signals (a post, an alert, a price move) without acting together",
        "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
        "base_rate": null,
        "channel": "coordination",
        "claim": "coordination, not ownership",
        "coins": [
          "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
          "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
          "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
          "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
          "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
          "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
          "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
          "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
          "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
          "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
        ],
        "coins_count": 10,
        "error_rate": {
          "value": null,
          "words": "not yet measured"
        },
        "evidence": [
          "abababababababababababababababababababababababababababababababab"
        ],
        "family": "timing",
        "found": null,
        "internal": true,
        "method": "excitation",
        "path": null,
        "statistic": {
          "a_first": 0,
          "b_first": 0,
          "delta_slots": 13,
          "expected": 1.03,
          "p": 5.120000000000003e-10,
          "q": 1.0240000000000006e-09,
          "same_slot": 10,
          "shared_coins": 10,
          "stratum": 1,
          "support": 10,
          "survives_any_coin": true
        },
        "strength": "moderate",
        "tier": "behaviour",
        "txs": [
          "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
          "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
          "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
          "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
          "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa",
          "4V6mkj6fqXEeE8E5d2cC3HXHLCbw2gAMMzunnuwf6VyDxmmQmA3CkRBWeCwozatRFMfZApscbiRoefBmJgHKqr9B",
          "4nzUg2kjj83Acc2o8MjpUpiA6M3a6VLsJKt9ET7iPyL9KZP1bP3pv2Kk4z5qpLvDUfQbcspp17WKvPxZveM89eho",
          "5CSXJbtFZfXEaXpPCNQVpWJu3ea4GRDxVCMXTPnicfYKR4KzMVvHfy4XeCQzuYCF9KPTTVUzwVaz9g5pyeCnX5Mg",
          "5GvGaEeMfgCVVmJ9SrRJn8Qj3McRi12aQrU8ab9ourqbPKzNGAzzagpQg3qyrDkhdqMi9aEngSgB9zgKtpbLLwbM",
          "5XCKdVpUYcNcKNZog6hwR2JFkgsw2PiL9rarqaEdXzG3EZaW3Y4mo93FKiYzZXtpAqUyFXf9wEsStr4hVraX2en2",
          "5urAAhSQF25GEzmCgWXLNryknZcHQv8hpn8UBnhFKdvkxHVUwFnb5b3SyVWSF7K9xxtjLSqbjJMA3ub4VvVdrBnq",
          "6wjDCfDU6dS9AEoLWt6C3HP59cLrtJotLkbbFLojSGco1ZwqPJJF4maty25VvCpi9WSeYaFFNnjBvnmkZK3Wsvz",
          "7eWinWZemB5wqCXpDxxQ8Gu1QsLVpuaFUJHKuwf9qA8B84YeExRKt28GeiGV2Ps6VkWEibADZmWExv7ahqXEtEC",
          "PvUwSS3HJTSxXNP9QrcaQ2o916c1kQH68xNABiGr64nR69k1KuqtmdjNrGNSBbKaLkqGjcQpoWRNAKXP7BHe1Uc",
          "TBN6r6vV6aWr6tyFXTXDq8xwApj3ngqz8rzUpzG4LbXaKwXBc4pcEQSQdp768htPvmhWwMj345cZRNvpewHYPBs",
          "qhubHWFnAb62vWz5T52CeEKS1WpiAhcmRA1tCZqFgVbqnKSkSY5VhgZZAs6NQZioTDzH3BkNgddCDCcyimN24WQ"
        ],
        "type": "co_excite",
        "via": null,
        "via_checked": null,
        "words": "7por…TeaQ and 7ktZ…iKFh traded 10 of the 10 coins both traded within 5 s of each other (chance alone: about 1.0; 30 coins read)"
      },
      {
        "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
        "about": "both wallets played the same coins the same uncommon way (entry timing, size, buys, exit timing, gain, share sold), more often than the coins' crowds and their own habits allow",
        "alternative": "the same trading app or strategy, set up the same way by different people",
        "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
        "base_rate": null,
        "channel": "coordination",
        "claim": "coordination, not ownership",
        "coins": [
          "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
          "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
          "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
          "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
          "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
          "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
          "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
          "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
          "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
          "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
        ],
        "coins_count": 10,
        "error_rate": {
          "value": null,
          "words": "not yet measured"
        },
        "evidence": [
          "abababababababababababababababababababababababababababababababab"
        ],
        "family": "playbook",
        "found": null,
        "internal": true,
        "method": "playbooks",
        "path": null,
        "statistic": {
          "a_first": 0,
          "b_first": 0,
          "delta_slots": 0,
          "expected": 4.42,
          "p": 0.00028233890675201026,
          "q": 0.0005646778135040205,
          "same_slot": 0,
          "shared_coins": 10,
          "stratum": 1,
          "support": 10,
          "survives_any_coin": true
        },
        "strength": "moderate",
        "tier": "behaviour",
        "txs": [
          "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
          "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
          "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
          "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
          "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa",
          "4V6mkj6fqXEeE8E5d2cC3HXHLCbw2gAMMzunnuwf6VyDxmmQmA3CkRBWeCwozatRFMfZApscbiRoefBmJgHKqr9B",
          "4nzUg2kjj83Acc2o8MjpUpiA6M3a6VLsJKt9ET7iPyL9KZP1bP3pv2Kk4z5qpLvDUfQbcspp17WKvPxZveM89eho",
          "5CSXJbtFZfXEaXpPCNQVpWJu3ea4GRDxVCMXTPnicfYKR4KzMVvHfy4XeCQzuYCF9KPTTVUzwVaz9g5pyeCnX5Mg",
          "5GvGaEeMfgCVVmJ9SrRJn8Qj3McRi12aQrU8ab9ourqbPKzNGAzzagpQg3qyrDkhdqMi9aEngSgB9zgKtpbLLwbM",
          "5XCKdVpUYcNcKNZog6hwR2JFkgsw2PiL9rarqaEdXzG3EZaW3Y4mo93FKiYzZXtpAqUyFXf9wEsStr4hVraX2en2",
          "5urAAhSQF25GEzmCgWXLNryknZcHQv8hpn8UBnhFKdvkxHVUwFnb5b3SyVWSF7K9xxtjLSqbjJMA3ub4VvVdrBnq",
          "6wjDCfDU6dS9AEoLWt6C3HP59cLrtJotLkbbFLojSGco1ZwqPJJF4maty25VvCpi9WSeYaFFNnjBvnmkZK3Wsvz",
          "7eWinWZemB5wqCXpDxxQ8Gu1QsLVpuaFUJHKuwf9qA8B84YeExRKt28GeiGV2Ps6VkWEibADZmWExv7ahqXEtEC",
          "PvUwSS3HJTSxXNP9QrcaQ2o916c1kQH68xNABiGr64nR69k1KuqtmdjNrGNSBbKaLkqGjcQpoWRNAKXP7BHe1Uc",
          "TBN6r6vV6aWr6tyFXTXDq8xwApj3ngqz8rzUpzG4LbXaKwXBc4pcEQSQdp768htPvmhWwMj345cZRNvpewHYPBs",
          "qhubHWFnAb62vWz5T52CeEKS1WpiAhcmRA1tCZqFgVbqnKSkSY5VhgZZAs6NQZioTDzH3BkNgddCDCcyimN24WQ"
        ],
        "type": "same_playbook",
        "via": null,
        "via_checked": null,
        "words": "7por…TeaQ and 7ktZ…iKFh played 10 of the same coins the same uncommon way"
      },
      {
        "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
        "about": "both wallets' trades were sent with the same uncommon settings (compute limit and price, tip, programs, how token accounts were opened)",
        "alternative": "wallets set up with the same trading software and the same custom settings",
        "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
        "base_rate": 2,
        "channel": "coordination",
        "claim": "coordination, not ownership",
        "coins": [
          "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
        ],
        "coins_count": 1,
        "error_rate": {
          "value": null,
          "words": "not yet measured"
        },
        "evidence": [
          "cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd"
        ],
        "family": "settings",
        "found": null,
        "internal": true,
        "method": "fingerprints",
        "path": null,
        "statistic": null,
        "strength": "moderate",
        "tier": "behaviour",
        "txs": [
          "4fFhrWA3xL89NuPV9wNbvPNZjbHTWa58A3MRTLSTzq9q1XeVxFN9KGGNbyULwym9ZZuS77LbJaZ2wabJXPgckm8q",
          "5gY84bkYamey3eQ9JKyKPeTtS69L42d6CZq6nucCtctWnGLgKMmToKZYrStH6tzfeub3VDqyzQsgJMetTy3j2Ytj"
        ],
        "type": "same_settings",
        "via": null,
        "via_checked": null,
        "words": "7por…TeaQ and 7ktZ…iKFh sent trades with the same uncommon settings (2 wallets use it)"
      },
      {
        "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
        "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
        "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
        "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
        "base_rate": null,
        "channel": "coordination",
        "claim": "coordination, not ownership",
        "coins": [
          "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
          "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
          "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
          "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
          "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
          "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
          "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
          "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
          "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
          "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
        ],
        "coins_count": 10,
        "error_rate": {
          "value": null,
          "words": "not yet measured"
        },
        "evidence": [
          "abababababababababababababababababababababababababababababababab"
        ],
        "family": "overlap",
        "found": null,
        "internal": true,
        "method": "overlap",
        "path": null,
        "statistic": {
          "a_first": 0,
          "b_first": 0,
          "delta_slots": 0,
          "expected": 1.8,
          "p": 0.006978003025527424,
          "q": 0.006978003025527424,
          "same_slot": 0,
          "shared_coins": 10,
          "stratum": 1,
          "support": 10,
          "survives_any_coin": false
        },
        "strength": "weak",
        "tier": "behaviour",
        "txs": [
          "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
          "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
          "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
          "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
          "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa",
          "4V6mkj6fqXEeE8E5d2cC3HXHLCbw2gAMMzunnuwf6VyDxmmQmA3CkRBWeCwozatRFMfZApscbiRoefBmJgHKqr9B",
          "4nzUg2kjj83Acc2o8MjpUpiA6M3a6VLsJKt9ET7iPyL9KZP1bP3pv2Kk4z5qpLvDUfQbcspp17WKvPxZveM89eho",
          "5CSXJbtFZfXEaXpPCNQVpWJu3ea4GRDxVCMXTPnicfYKR4KzMVvHfy4XeCQzuYCF9KPTTVUzwVaz9g5pyeCnX5Mg",
          "5GvGaEeMfgCVVmJ9SrRJn8Qj3McRi12aQrU8ab9ourqbPKzNGAzzagpQg3qyrDkhdqMi9aEngSgB9zgKtpbLLwbM",
          "5XCKdVpUYcNcKNZog6hwR2JFkgsw2PiL9rarqaEdXzG3EZaW3Y4mo93FKiYzZXtpAqUyFXf9wEsStr4hVraX2en2",
          "5urAAhSQF25GEzmCgWXLNryknZcHQv8hpn8UBnhFKdvkxHVUwFnb5b3SyVWSF7K9xxtjLSqbjJMA3ub4VvVdrBnq",
          "6wjDCfDU6dS9AEoLWt6C3HP59cLrtJotLkbbFLojSGco1ZwqPJJF4maty25VvCpi9WSeYaFFNnjBvnmkZK3Wsvz",
          "7eWinWZemB5wqCXpDxxQ8Gu1QsLVpuaFUJHKuwf9qA8B84YeExRKt28GeiGV2Ps6VkWEibADZmWExv7ahqXEtEC",
          "PvUwSS3HJTSxXNP9QrcaQ2o916c1kQH68xNABiGr64nR69k1KuqtmdjNrGNSBbKaLkqGjcQpoWRNAKXP7BHe1Uc",
          "TBN6r6vV6aWr6tyFXTXDq8xwApj3ngqz8rzUpzG4LbXaKwXBc4pcEQSQdp768htPvmhWwMj345cZRNvpewHYPBs",
          "qhubHWFnAb62vWz5T52CeEKS1WpiAhcmRA1tCZqFgVbqnKSkSY5VhgZZAs6NQZioTDzH3BkNgddCDCcyimN24WQ"
        ],
        "type": "rare_overlap",
        "via": null,
        "via_checked": null,
        "words": "7por…TeaQ and 7ktZ…iKFh both traded 10 uncommon coins over 2 days (the rarest traded by 8 wallets)"
      }
    ],
    "links_shown": 5,
    "members": [
      "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
      "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
    ],
    "robustness": 1.0,
    "robustness_words": "holds with any one piece of its evidence left out",
    "size": 2,
    "sol_in": 2.0,
    "strength": "strong",
    "tier": "behaviour",
    "types": [
      "co_entry",
      "co_excite",
      "rare_overlap",
      "same_playbook",
      "same_settings"
    ],
    "words": "2 wallets moving together: trading the same uncommon coins, playing coins the same way, the same uncommon trade settings and entering or selling the same coins within moments, across 10 coins (coordination, not ownership)"
  },
  "internal": true,
  "kind": "group",
  "members_info": [
    {
      "coins": 10,
      "first_s": 279.8,
      "role": "holder",
      "short": "7por…TeaQ",
      "sol_in": 1.0,
      "wallet": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ"
    },
    {
      "coins": 10,
      "first_s": 279.8,
      "role": "holder",
      "short": "7ktZ…iKFh",
      "sol_in": 1.0,
      "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
    }
  ],
  "run": {
    "built_at": "2026-12-20T12:00:00Z",
    "coins": 30,
    "from": "2026-12-06T12:00:00Z",
    "id": 1,
    "method": "ownership/2.1",
    "to": "2026-12-20T12:00:00Z",
    "wallets": 30
  },
  "sources": [
    "solana"
  ],
  "words": {
    "headline": "2 wallets moving together (strong; coordination, not ownership); at least two of them were among the early buyers of 10 graduates in the last 60 days read.",
    "notes": [
      "Moving together is coordination, not ownership: wallets that act at the same moments may be run by different people using the same tools or reacting to the same signal. One owner is said only when a paper trail (funding, transfers, transactions signed together, a lookup table one controls) backs it."
    ]
  }
} as const

/** X and Y’s group for a holder with holders_see_unvalidated on (unvalidated). */
export const groupUnvalidated = {
  "behaviour": {
    "public": false,
    "shown": true,
    "unvalidated": true,
    "words": null
  },
  "coins": [
    {
      "graduated_at": "2026-12-20T08:00:00Z",
      "members": [
        {
          "first_s": 479.6,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
        },
        {
          "first_s": 479.6,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ"
        }
      ],
      "mint": "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
      "symbol": "C27"
    },
    {
      "graduated_at": "2026-12-20T05:00:00Z",
      "members": [
        {
          "first_s": 435.2,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
        },
        {
          "first_s": 435.2,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ"
        }
      ],
      "mint": "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
      "symbol": "C24"
    },
    {
      "graduated_at": "2026-12-20T02:00:00Z",
      "members": [
        {
          "first_s": 390.8,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
        },
        {
          "first_s": 390.8,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ"
        }
      ],
      "mint": "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
      "symbol": "C21"
    },
    {
      "graduated_at": "2026-12-19T23:00:00Z",
      "members": [
        {
          "first_s": 346.4,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
        },
        {
          "first_s": 346.4,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ"
        }
      ],
      "mint": "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
      "symbol": "C18"
    },
    {
      "graduated_at": "2026-12-19T20:00:00Z",
      "members": [
        {
          "first_s": 302.0,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
        },
        {
          "first_s": 302.0,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ"
        }
      ],
      "mint": "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
      "symbol": "C15"
    },
    {
      "graduated_at": "2026-12-19T17:00:00Z",
      "members": [
        {
          "first_s": 257.6,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
        },
        {
          "first_s": 257.6,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ"
        }
      ],
      "mint": "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
      "symbol": "C12"
    },
    {
      "graduated_at": "2026-12-19T14:00:00Z",
      "members": [
        {
          "first_s": 213.2,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
        },
        {
          "first_s": 213.2,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ"
        }
      ],
      "mint": "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
      "symbol": "C9"
    },
    {
      "graduated_at": "2026-12-19T11:00:00Z",
      "members": [
        {
          "first_s": 168.8,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
        },
        {
          "first_s": 168.8,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ"
        }
      ],
      "mint": "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
      "symbol": "C6"
    },
    {
      "graduated_at": "2026-12-19T08:00:00Z",
      "members": [
        {
          "first_s": 124.4,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
        },
        {
          "first_s": 124.4,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ"
        }
      ],
      "mint": "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
      "symbol": "C3"
    },
    {
      "graduated_at": "2026-12-19T05:00:00Z",
      "members": [
        {
          "first_s": 80.0,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
        },
        {
          "first_s": 80.0,
          "sells": 0,
          "sol_in": 0.1,
          "wallet": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ"
        }
      ],
      "mint": "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5",
      "symbol": "C0"
    }
  ],
  "coverage": {
    "words": "From graduates' early windows the brain read in the last 60 days (each pool's first minutes and each bonding curve's last minutes); trading outside them isn't seen."
  },
  "format": "ownership/2",
  "group": {
    "capped": false,
    "claim": "coordination, not ownership",
    "coins": [
      "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
      "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
      "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
      "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
      "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
      "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
      "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
      "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
      "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
      "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
    ],
    "coins_count": 10,
    "coins_together": 10,
    "core": [
      "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
      "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
    ],
    "error_rate": {
      "co_entry": {
        "strong": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "co_excite": {
        "moderate": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "rare_overlap": {
        "weak": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "same_playbook": {
        "moderate": {
          "value": null,
          "words": "not yet measured"
        }
      },
      "same_settings": {
        "moderate": {
          "value": null,
          "words": "not yet measured"
        }
      }
    },
    "families": [
      "overlap",
      "playbook",
      "settings",
      "timing"
    ],
    "id": "e0bb88848ed34851",
    "internal": false,
    "kind": "coordination",
    "links": [
      {
        "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
        "about": "both wallets entered the same coins within a few slots of each other, more often than chance allows",
        "alternative": "both may react to the same public signal (a launch, a listing, a post) with fast tools; timing shows coordination, never one owner",
        "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
        "base_rate": null,
        "channel": "coordination",
        "claim": "coordination, not ownership",
        "coins": [
          "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
          "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
          "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
          "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
          "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
          "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
          "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
          "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
          "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
          "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
        ],
        "coins_count": 10,
        "error_rate": {
          "value": null,
          "words": "not yet measured"
        },
        "evidence": [
          "abababababababababababababababababababababababababababababababab"
        ],
        "family": "timing",
        "found": null,
        "internal": false,
        "method": "co_trading",
        "path": null,
        "statistic": {
          "a_first": 0,
          "b_first": 0,
          "delta_slots": 2,
          "expected": 1.5,
          "p": 5.918445352826328e-09,
          "q": 1.1836890705652656e-08,
          "same_slot": 10,
          "shared_coins": 10,
          "stratum": 1,
          "support": 10,
          "survives_any_coin": true
        },
        "strength": "strong",
        "tier": "behaviour",
        "txs": [
          "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
          "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
          "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
          "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
          "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
        ],
        "type": "co_entry",
        "unvalidated": true,
        "via": null,
        "via_checked": null,
        "words": "7por…TeaQ and 7ktZ…iKFh entered 10 of the 10 coins both traded within 2 slots of each other (chance alone: about 1.5; 30 coins read)"
      },
      {
        "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
        "about": "one wallet traded the same coins within a lag of the other (seconds to minutes, not the same moment), in more coins than the coins' own crowds and the wallets' own timing allow",
        "alternative": "both may react, with different delays, to the same signals (a post, an alert, a price move) without acting together",
        "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
        "base_rate": null,
        "channel": "coordination",
        "claim": "coordination, not ownership",
        "coins": [
          "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
          "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
          "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
          "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
          "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
          "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
          "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
          "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
          "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
          "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
        ],
        "coins_count": 10,
        "error_rate": {
          "value": null,
          "words": "not yet measured"
        },
        "evidence": [
          "abababababababababababababababababababababababababababababababab"
        ],
        "family": "timing",
        "found": null,
        "internal": false,
        "method": "excitation",
        "path": null,
        "statistic": {
          "a_first": 0,
          "b_first": 0,
          "delta_slots": 13,
          "expected": 1.03,
          "p": 5.120000000000003e-10,
          "q": 1.0240000000000006e-09,
          "same_slot": 10,
          "shared_coins": 10,
          "stratum": 1,
          "support": 10,
          "survives_any_coin": true
        },
        "strength": "moderate",
        "tier": "behaviour",
        "txs": [
          "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
          "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
          "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
          "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
          "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
        ],
        "type": "co_excite",
        "unvalidated": true,
        "via": null,
        "via_checked": null,
        "words": "7por…TeaQ and 7ktZ…iKFh traded 10 of the 10 coins both traded within 5 s of each other (chance alone: about 1.0; 30 coins read)"
      },
      {
        "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
        "about": "both wallets played the same coins the same uncommon way (entry timing, size, buys, exit timing, gain, share sold), more often than the coins' crowds and their own habits allow",
        "alternative": "the same trading app or strategy, set up the same way by different people",
        "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
        "base_rate": null,
        "channel": "coordination",
        "claim": "coordination, not ownership",
        "coins": [
          "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
          "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
          "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
          "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
          "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
          "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
          "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
          "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
          "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
          "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
        ],
        "coins_count": 10,
        "error_rate": {
          "value": null,
          "words": "not yet measured"
        },
        "evidence": [
          "abababababababababababababababababababababababababababababababab"
        ],
        "family": "playbook",
        "found": null,
        "internal": false,
        "method": "playbooks",
        "path": null,
        "statistic": {
          "a_first": 0,
          "b_first": 0,
          "delta_slots": 0,
          "expected": 4.42,
          "p": 0.00028233890675201026,
          "q": 0.0005646778135040205,
          "same_slot": 0,
          "shared_coins": 10,
          "stratum": 1,
          "support": 10,
          "survives_any_coin": true
        },
        "strength": "moderate",
        "tier": "behaviour",
        "txs": [
          "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
          "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
          "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
          "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
          "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
        ],
        "type": "same_playbook",
        "unvalidated": true,
        "via": null,
        "via_checked": null,
        "words": "7por…TeaQ and 7ktZ…iKFh played 10 of the same coins the same uncommon way"
      },
      {
        "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
        "about": "both wallets' trades were sent with the same uncommon settings (compute limit and price, tip, programs, how token accounts were opened)",
        "alternative": "wallets set up with the same trading software and the same custom settings",
        "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
        "base_rate": 2,
        "channel": "coordination",
        "claim": "coordination, not ownership",
        "coins": [
          "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
        ],
        "coins_count": 1,
        "error_rate": {
          "value": null,
          "words": "not yet measured"
        },
        "evidence": [
          "cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd"
        ],
        "family": "settings",
        "found": null,
        "internal": false,
        "method": "fingerprints",
        "path": null,
        "statistic": null,
        "strength": "moderate",
        "tier": "behaviour",
        "txs": [
          "4fFhrWA3xL89NuPV9wNbvPNZjbHTWa58A3MRTLSTzq9q1XeVxFN9KGGNbyULwym9ZZuS77LbJaZ2wabJXPgckm8q",
          "5gY84bkYamey3eQ9JKyKPeTtS69L42d6CZq6nucCtctWnGLgKMmToKZYrStH6tzfeub3VDqyzQsgJMetTy3j2Ytj"
        ],
        "type": "same_settings",
        "unvalidated": true,
        "via": null,
        "via_checked": null,
        "words": "7por…TeaQ and 7ktZ…iKFh sent trades with the same uncommon settings (2 wallets use it)"
      },
      {
        "a": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh",
        "about": "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
        "alternative": "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
        "b": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
        "base_rate": null,
        "channel": "coordination",
        "claim": "coordination, not ownership",
        "coins": [
          "3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA",
          "3JF3sEqM796hk5WFqA6EtmEwJQ9quALszsfJyvXNQKy3",
          "36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv",
          "2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o",
          "2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g",
          "2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z",
          "2HTciirCEfeJeikeHgCTXdfVe1zpoD3ackfU7DrPCL8S",
          "25hjHpTATmkdET17ynDhf1MCuYNDn1z7wXfVw5iaxLAK",
          "swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC",
          "gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5"
        ],
        "coins_count": 10,
        "error_rate": {
          "value": null,
          "words": "not yet measured"
        },
        "evidence": [
          "abababababababababababababababababababababababababababababababab"
        ],
        "family": "overlap",
        "found": null,
        "internal": false,
        "method": "overlap",
        "path": null,
        "statistic": {
          "a_first": 0,
          "b_first": 0,
          "delta_slots": 0,
          "expected": 1.8,
          "p": 0.006978003025527424,
          "q": 0.006978003025527424,
          "same_slot": 0,
          "shared_coins": 10,
          "stratum": 1,
          "support": 10,
          "survives_any_coin": false
        },
        "strength": "weak",
        "tier": "behaviour",
        "txs": [
          "25xn4qew9rmxFXu1C2h7rpkZyZJZM6yBB4YjNJJxcMm5C9xAERWc3uSRsYuehF3aYqJHSWUd2SYR4wdBDdLQfhgv",
          "2Mrxk9bUDTjrRfHNSsVttRcvFdTedYj6J48YtfwmbY4g4cxRUXzZ9TSRXhg5XTbLtZ64VMBwTvreqtq4MKy3Nrwk",
          "2tLgccGUz1rLRoJjtgztUHjfiGzVNgqxSXr8Zjfj7ppG2nvwKGWbS6opXebKoxBRjWkunyuXR7r3PFyWzMiVSbau",
          "3P8fjYs434cJh7wYgwMyEYUAqqEWenSDdsurDLPpA38JWpkxqoapHT4b4SzWzK4BuyofpFHEKBmWFa2XVqQZFCHD",
          "4TB38zRwDrgobu9CXh8tTLov8BSUTVMDrixcrgRzAao1D9ZYagcFWJv6jJnndE1DTYoEbszTMkRaApcNtKymyNZa"
        ],
        "type": "rare_overlap",
        "unvalidated": true,
        "via": null,
        "via_checked": null,
        "words": "7por…TeaQ and 7ktZ…iKFh both traded 10 uncommon coins over 2 days (the rarest traded by 8 wallets)"
      }
    ],
    "links_shown": 5,
    "members": [
      "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ",
      "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
    ],
    "robustness": 1.0,
    "robustness_words": "holds with any one piece of its evidence left out",
    "size": 2,
    "sol_in": 2.0,
    "strength": "strong",
    "tier": "behaviour",
    "types": [
      "co_entry",
      "co_excite",
      "rare_overlap",
      "same_playbook",
      "same_settings"
    ],
    "unvalidated": true,
    "words": "2 wallets moving together: trading the same uncommon coins, playing coins the same way, the same uncommon trade settings and entering or selling the same coins within moments, across 10 coins (coordination, not ownership)"
  },
  "internal": false,
  "kind": "group",
  "members_info": [
    {
      "coins": 10,
      "first_s": 279.8,
      "role": "holder",
      "short": "7por…TeaQ",
      "sol_in": 1.0,
      "wallet": "7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ"
    },
    {
      "coins": 10,
      "first_s": 279.8,
      "role": "holder",
      "short": "7ktZ…iKFh",
      "sol_in": 1.0,
      "wallet": "7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh"
    }
  ],
  "run": {
    "built_at": "2026-12-20T12:00:00Z",
    "coins": 30,
    "from": "2026-12-06T12:00:00Z",
    "id": 1,
    "method": "ownership/2.1",
    "to": "2026-12-20T12:00:00Z",
    "wallets": 30
  },
  "sources": [
    "solana"
  ],
  "words": {
    "headline": "2 wallets moving together (strong; coordination, not ownership); at least two of them were among the early buyers of 10 graduates in the last 60 days read.",
    "notes": [
      "Coordination marked \"not yet validated\" is shown before the validation report has measured it, at the owner's choice: its error rate isn't known yet, and some of it may be chance or a shared tool rather than coordination.",
      "Moving together is coordination, not ownership: wallets that act at the same moments may be run by different people using the same tools or reacting to the same signal. One owner is said only when a paper trail (funding, transfers, transactions signed together, a lookup table one controls) backs it."
    ]
  }
} as const

export const X = '7ktZK7a28phex41kcsct6YBHQt38MMezsoecq1UuiKFh'
export const Y = '7porTR32j7zt69GG4AwoPQx3f3FL2RLpSDKGtPXWTeaQ'
export const A = '86V32cu56KBneWGHoNFUYv36dg68ig66fqyu7uhuSysE'
export const B = '8AQLAvN5gcV1nbWoEfaPqnorsqJLPjmvEFeZBHkWCKBw'
export const COIN_READ = 'swqrv48gsrwpBFbftEwnP2vB4jckpvfGJfXkwaniLCC'
export const COIN_TOGETHER = 'gBxS1f6uyyGPuW5MzGBukidSb71jdsCb5fZaoSzULE5'
export const COIN_MISSING = '3hkpj3dQevt4ad1JSx3ke1sWmMR3wYToMKfFLCnxtKuH'
export const GROUP_A = '7tj9biW3KRJ7EEWmVUGigHiouCTXhV2dzcyvwma7Cyu7'
export const GROUP_B = '7xeSk1y3uibLNKmGvmbdyAVa9MfjNYiTZ2eb19chxKDp'
