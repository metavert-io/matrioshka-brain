// The substance check's answers for the web's tests, as the brain served them
// in its own integration tests (crates/service/tests/community_substance.rs,
// SUBSTANCE_DUMP): the real three.ws coin (developer), a copycat with its name
// and ticker that pays its developer (code), a real fork (claims a product, no
// code found), the real HODL coin (pure), and AI's numbers per class.
import type { Classes, Substance } from './substance.ts'

export const developer: Substance = {
  "about": "A linked repo has real code, and the project itself names this coin's mint.",
  "checked_at": 1797767400000,
  "checks": 1,
  "claims_software": true,
  "class": "developer",
  "evidence": [
    {
      "evidence": "bdd9fa0a70ff0dea6379b029028e3c8248b1689ba72d832ae4cb99020f87c1dd",
      "kind": "fee_sharing",
      "label": "pump.fun fee sharing on Solana",
      "url": "https://solscan.io/account/9wgvwps9qK5jNniC5RJdrYCfaV3CLKTnxYVqBjXwegEV"
    },
    {
      "evidence": "dc41e196fa67aeb4a5fcb36f6105eb76877de3931ac9fd06c4967d57cf9d2e00",
      "kind": "fee_accounts",
      "label": "Who the fees go to, on Solana"
    },
    {
      "evidence": "2d919962a83a7a9ec75a0cb97f175814ca568f2c731ea0d38d706f9f93bb88ed",
      "kind": "website",
      "label": "The coin's website",
      "url": "https://three.ws/"
    },
    {
      "evidence": "38c508f67df4d2144c51af1fe1cdbd00e2293101c01c85936c545136db688192",
      "kind": "model",
      "label": "The model's reading of the README and files"
    },
    {
      "evidence": "b823d6ee73f860826a18c6436dcc2954a4adc47cdd26702927775d51551c0d6e",
      "kind": "github",
      "label": "The repo",
      "url": "https://github.com/example-dev/three.ws"
    },
    {
      "evidence": "4ddd2c4fee93ef93e5ee68c0eeedbf57b6fb52c167676e5ed28de66e7d5aed17",
      "kind": "github",
      "label": "The repo's top-level files",
      "url": "https://github.com/example-dev/three.ws"
    },
    {
      "evidence": "da0b4f53137624fb4f89eeb58928237d506494308f6725d021695459297d0301",
      "kind": "readme",
      "label": "The repo's README",
      "url": "https://github.com/example-dev/three.ws/blob/main/README.md"
    },
    {
      "evidence": "dc121ad445f3b295a585f8030311044b1615197d767d64c5624847f6d3e2b18c",
      "kind": "github",
      "label": "Commits before the coin",
      "url": "https://github.com/example-dev/three.ws/commits"
    },
    {
      "evidence": "2d1eb6fc92251c61c4694e674d7d9b9c330585279415aec5ce4cd4748030da3e",
      "kind": "github",
      "label": "Weeks with commits",
      "url": "https://github.com/example-dev/three.ws/graphs/commit-activity"
    },
    {
      "evidence": "2962668f0eb1494e19ffa408da369ecd905422be31abe6bcc59e7661ee5fd84b",
      "kind": "github",
      "label": "Issues from others before the coin",
      "url": "https://github.com/example-dev/three.ws/issues"
    },
    {
      "evidence": "2962668f0eb1494e19ffa408da369ecd905422be31abe6bcc59e7661ee5fd84b",
      "kind": "github",
      "label": "Pull requests from others before the coin",
      "url": "https://github.com/example-dev/three.ws/issues"
    },
    {
      "evidence": "ce4dcc1c4a4539b00a7ad035859dfce2a254fbc9239b5e5db11da6a2804473b1",
      "kind": "github",
      "label": "A GitHub account",
      "url": "https://github.com/example-dev"
    }
  ],
  "fee_sharing": {
    "active": true,
    "config": "9wgvwps9qK5jNniC5RJdrYCfaV3CLKTnxYVqBjXwegEV",
    "locked": true,
    "shares": [
      {
        "account": "71zp…Sd",
        "github": {
          "claimed_sol": 4745.5,
          "claimed_words": "4,745.5 SOL",
          "coins_seen": 1,
          "commits_to_repo": true,
          "last_claimed": 1797755716000,
          "login": "example-dev",
          "owns_repo": true,
          "url": "https://github.com/example-dev",
          "user_id": "22895867"
        },
        "share_pct": 100.0,
        "url": "https://solscan.io/account/71zpR8ZGSo4tEgWf8AmyuPcx3fzYjqwTDSAuhwQxBmSd"
      }
    ],
    "url": "https://solscan.io/account/9wgvwps9qK5jNniC5RJdrYCfaV3CLKTnxYVqBjXwegEV"
  },
  "format": "mb-substance/1",
  "label": "Its project names this coin",
  "links": [],
  "mint": "FeMbDoX7R1Psc4GEcvJdsbNbZA3bfztcyDCatJVJpump",
  "model": {
    "confidence": "high",
    "copy_of": null,
    "copy_said": false,
    "matches": "yes",
    "template": false,
    "what_it_is": "Tools that turn text or photos into rigged 3D avatars for AI agents."
  },
  "next_at": null,
  "pool": "3hReEpoo1ThreeWsPooLAbcdefghijkmnopqrstuvwxy",
  "repo": {
    "accounts": [
      {
        "age_days": 3480,
        "created_at": 1476732117000,
        "login": "example-dev",
        "url": "https://github.com/example-dev"
      }
    ],
    "activity": "some",
    "aimed_at_ai": false,
    "clones_of": null,
    "commit_days": 4,
    "commits": 100,
    "commits_capped": true,
    "contributors": 0,
    "copy": [],
    "created_at": 1767905163000,
    "files": 67,
    "fork_of": null,
    "forks": 92,
    "found_in": "the coin's website",
    "full_name": "example-dev/three.ws",
    "has_code": true,
    "homepage_is_site": true,
    "language": "JavaScript",
    "name": "three.ws",
    "names_mint_in": [
      "readme",
      "site"
    ],
    "names_ticker": true,
    "older_accounts": 1,
    "outside_issues": 0,
    "outside_prs": 0,
    "owner": "example-dev",
    "predates_days": 110.4,
    "pushed_at": 1797767180000,
    "source_files": null,
    "stars": 311,
    "two_way": true,
    "two_way_by": "mint",
    "url": "https://github.com/example-dev/three.ws",
    "weeks_active": 3,
    "whole_tree": false
  },
  "sources": [
    "github",
    "solana"
  ],
  "state": "done",
  "website": "three.ws",
  "website_read": "read",
  "words": "Its project names this coin: example-dev/three.ws names this coin's mint in its README. That shows where the project points; it says nothing about who created the coin. The repo was made 110 days before the coin graduated; 100+ commits on 4 days are dated before it (dates their authors set); owned by an account made in 2016. 100% of its creator fees go to GitHub account example-dev on pump.fun; that account has claimed 4,745.5 SOL in fees in all, from every coin that pays it.",
  "x_bio": "not read: there is no free access to X"
}

export const copycat: Substance = {
  "about": "A linked repo has real code, but nothing from the project names this coin: it may only use the project's name.",
  "checked_at": 1797767400000,
  "checks": 1,
  "claims_software": true,
  "class": "code",
  "evidence": [
    {
      "evidence": "aba4b75276b0d3b1801bb5401faefe88316eaee617735ba183599bd644d7bc49",
      "kind": "fee_sharing",
      "label": "pump.fun fee sharing on Solana",
      "url": "https://solscan.io/account/yycyx9Ep11hK27DGetoWuWwbrrxPrnThvSK6qmSPxAZ"
    },
    {
      "evidence": "dc41e196fa67aeb4a5fcb36f6105eb76877de3931ac9fd06c4967d57cf9d2e00",
      "kind": "fee_accounts",
      "label": "Who the fees go to, on Solana"
    },
    {
      "evidence": "2d919962a83a7a9ec75a0cb97f175814ca568f2c731ea0d38d706f9f93bb88ed",
      "kind": "website",
      "label": "The coin's website",
      "url": "https://three.ws/"
    },
    {
      "evidence": "adebe1fc24c69deb422bd31da480995de6094767bf3248c23b0084f7164b729f",
      "kind": "model",
      "label": "The model's reading of the README and files"
    },
    {
      "evidence": "b823d6ee73f860826a18c6436dcc2954a4adc47cdd26702927775d51551c0d6e",
      "kind": "github",
      "label": "The repo",
      "url": "https://github.com/example-dev/three.ws"
    },
    {
      "evidence": "4ddd2c4fee93ef93e5ee68c0eeedbf57b6fb52c167676e5ed28de66e7d5aed17",
      "kind": "github",
      "label": "The repo's top-level files",
      "url": "https://github.com/example-dev/three.ws"
    },
    {
      "evidence": "da0b4f53137624fb4f89eeb58928237d506494308f6725d021695459297d0301",
      "kind": "readme",
      "label": "The repo's README",
      "url": "https://github.com/example-dev/three.ws/blob/main/README.md"
    },
    {
      "evidence": "dc121ad445f3b295a585f8030311044b1615197d767d64c5624847f6d3e2b18c",
      "kind": "github",
      "label": "Commits before the coin",
      "url": "https://github.com/example-dev/three.ws/commits"
    },
    {
      "evidence": "2d1eb6fc92251c61c4694e674d7d9b9c330585279415aec5ce4cd4748030da3e",
      "kind": "github",
      "label": "Weeks with commits",
      "url": "https://github.com/example-dev/three.ws/graphs/commit-activity"
    },
    {
      "evidence": "2962668f0eb1494e19ffa408da369ecd905422be31abe6bcc59e7661ee5fd84b",
      "kind": "github",
      "label": "Issues from others before the coin",
      "url": "https://github.com/example-dev/three.ws/issues"
    },
    {
      "evidence": "2962668f0eb1494e19ffa408da369ecd905422be31abe6bcc59e7661ee5fd84b",
      "kind": "github",
      "label": "Pull requests from others before the coin",
      "url": "https://github.com/example-dev/three.ws/issues"
    },
    {
      "evidence": "ce4dcc1c4a4539b00a7ad035859dfce2a254fbc9239b5e5db11da6a2804473b1",
      "kind": "github",
      "label": "A GitHub account",
      "url": "https://github.com/example-dev"
    }
  ],
  "fee_sharing": {
    "active": true,
    "config": "yycyx9Ep11hK27DGetoWuWwbrrxPrnThvSK6qmSPxAZ",
    "locked": true,
    "shares": [
      {
        "account": "71zp…Sd",
        "github": {
          "claimed_sol": 4745.5,
          "claimed_words": "4,745.5 SOL",
          "coins_seen": 2,
          "commits_to_repo": true,
          "last_claimed": 1797755716000,
          "login": "example-dev",
          "owns_repo": true,
          "url": "https://github.com/example-dev",
          "user_id": "22895867"
        },
        "share_pct": 100.0,
        "url": "https://solscan.io/account/71zpR8ZGSo4tEgWf8AmyuPcx3fzYjqwTDSAuhwQxBmSd"
      }
    ],
    "url": "https://solscan.io/account/yycyx9Ep11hK27DGetoWuWwbrrxPrnThvSK6qmSPxAZ"
  },
  "format": "mb-substance/1",
  "label": "Links a repo with code",
  "links": [],
  "mint": "D4vdWAXZNgQx1DjDDnouUBNTyMJBEEg7jLEAJrNHpump",
  "model": {
    "confidence": "high",
    "copy_of": null,
    "copy_said": false,
    "matches": "yes",
    "template": false,
    "what_it_is": "Tools that turn text or photos into rigged 3D avatars."
  },
  "next_at": null,
  "pool": "CopycatThreeWsPoo1Abcdefghijkmnopqrstuvwxy1",
  "repo": {
    "accounts": [
      {
        "age_days": 3563,
        "created_at": 1476732117000,
        "login": "example-dev",
        "url": "https://github.com/example-dev"
      }
    ],
    "activity": "some",
    "aimed_at_ai": false,
    "clones_of": null,
    "commit_days": 4,
    "commits": 100,
    "commits_capped": true,
    "contributors": 0,
    "copy": [],
    "created_at": 1767905163000,
    "files": 67,
    "fork_of": null,
    "forks": 92,
    "found_in": "the coin's website",
    "full_name": "example-dev/three.ws",
    "has_code": true,
    "homepage_is_site": true,
    "language": "JavaScript",
    "name": "three.ws",
    "names_mint_in": [],
    "names_ticker": true,
    "older_accounts": 1,
    "outside_issues": 0,
    "outside_prs": 0,
    "owner": "example-dev",
    "predates_days": 193.3,
    "pushed_at": 1797767180000,
    "source_files": null,
    "stars": 311,
    "two_way": false,
    "two_way_by": null,
    "url": "https://github.com/example-dev/three.ws",
    "weeks_active": 15,
    "whole_tree": false
  },
  "sources": [
    "github",
    "solana"
  ],
  "state": "done",
  "website": "three.ws",
  "website_read": "read",
  "words": "Links a repo with code: example-dev/three.ws has source code. The repo was made 193 days before the coin graduated; 100+ commits on 4 days are dated before it (dates their authors set); owned by an account made in 2016. Nothing from the project names this coin's mint, so it may only use the project's name. Its README names the coin's ticker, but other coins can share a ticker. 100% of its creator fees go to GitHub account example-dev on pump.fun; that account has claimed 4,745.5 SOL in fees in all, from every coin that pays it (the brain has seen 2 coins paying it).",
  "x_bio": "not read: there is no free access to X"
}

export const fork: Substance = {
  "about": "The coin claims to be software, but no code of its own was found.",
  "checked_at": 1797767400000,
  "checks": 1,
  "claims_software": true,
  "class": "claims_no_code",
  "evidence": [
    {
      "evidence": "4196d6bb7b989b04333ca6ddecd53fb5a9fa80490f586bfa4e4af005a6a88531",
      "kind": "fee_sharing",
      "label": "pump.fun fee sharing on Solana",
      "url": "https://solscan.io/account/BYC8ARGyaTxeShf61Eu21fbXs6ZsnLfoUSaKg9gJMoCc"
    },
    {
      "evidence": "c4b9fb811c70c77b83622a7e45a0d1d240b934ffd134bb3144f70888f9125bc7",
      "kind": "model",
      "label": "The model's reading of the README and files"
    },
    {
      "evidence": "e51f4d7547286b0a7d5ac4fb2242ea71f9cdd2c3593f76843e6d674ef24183f5",
      "kind": "github",
      "label": "The repo",
      "url": "https://github.com/example-fork/three.ws"
    },
    {
      "evidence": "4ddd2c4fee93ef93e5ee68c0eeedbf57b6fb52c167676e5ed28de66e7d5aed17",
      "kind": "github",
      "label": "The repo's top-level files",
      "url": "https://github.com/example-fork/three.ws"
    },
    {
      "evidence": "da0b4f53137624fb4f89eeb58928237d506494308f6725d021695459297d0301",
      "kind": "readme",
      "label": "The repo's README",
      "url": "https://github.com/example-fork/three.ws/blob/main/README.md"
    },
    {
      "evidence": "d53d18c23212ea7b6300594bb89bce60218f6eff2b9d628b8cc42d3e79bbd5ab",
      "kind": "github",
      "label": "Commits before the coin",
      "url": "https://github.com/example-fork/three.ws/commits"
    },
    {
      "evidence": "6e46dd10defc9b56c29a6ec56b508c21f54c08192194e4df25bf36f0c9c3c279",
      "kind": "github",
      "label": "Weeks with commits",
      "url": "https://github.com/example-fork/three.ws/graphs/commit-activity"
    },
    {
      "evidence": "2962668f0eb1494e19ffa408da369ecd905422be31abe6bcc59e7661ee5fd84b",
      "kind": "github",
      "label": "Issues from others before the coin",
      "url": "https://github.com/example-fork/three.ws/issues"
    },
    {
      "evidence": "2962668f0eb1494e19ffa408da369ecd905422be31abe6bcc59e7661ee5fd84b",
      "kind": "github",
      "label": "Pull requests from others before the coin",
      "url": "https://github.com/example-fork/three.ws/issues"
    },
    {
      "evidence": "aae53730b8fef1248e618281c01541e5ca557a29ee885a45af4918dfb0fba19f",
      "kind": "github",
      "label": "A GitHub account",
      "url": "https://github.com/example-fork"
    }
  ],
  "fee_sharing": null,
  "format": "mb-substance/1",
  "label": "Claims software, no code counted",
  "links": [
    "example-fork/three.ws"
  ],
  "mint": "k7FaK87WHGVXzkaoHb7CdVPgkKDQhZ29VLDeBVbDfYn",
  "model": {
    "confidence": "high",
    "copy_of": null,
    "copy_said": false,
    "matches": "yes",
    "template": false,
    "what_it_is": "A 3D avatar toolkit."
  },
  "next_at": null,
  "pool": null,
  "repo": {
    "accounts": [
      {
        "age_days": 411,
        "created_at": 1762090275000,
        "login": "example-fork",
        "url": "https://github.com/example-fork"
      }
    ],
    "activity": "none",
    "aimed_at_ai": false,
    "clones_of": null,
    "commit_days": 0,
    "commits": 0,
    "commits_capped": false,
    "contributors": 0,
    "copy": [
      "fork"
    ],
    "created_at": 1777418103000,
    "files": 67,
    "fork_of": "example-dev/three.ws",
    "forks": 0,
    "found_in": "the coin's own words",
    "full_name": "example-fork/three.ws",
    "has_code": true,
    "homepage_is_site": false,
    "language": null,
    "name": "three.ws",
    "names_mint_in": [],
    "names_ticker": false,
    "older_accounts": 1,
    "outside_issues": 0,
    "outside_prs": 0,
    "owner": "example-fork",
    "predates_days": 234.5,
    "pushed_at": 1790235348000,
    "source_files": null,
    "stars": 0,
    "two_way": false,
    "two_way_by": null,
    "url": "https://github.com/example-fork/three.ws",
    "weeks_active": null,
    "whole_tree": false
  },
  "sources": [
    "github",
    "solana"
  ],
  "state": "done",
  "website": null,
  "website_read": null,
  "words": "Claims software, no code counted: example-fork/three.ws is a fork of example-dev/three.ws, made 235 days before the brain saw it trading.",
  "x_bio": "not read: there is no free access to X"
}

export const pure: Substance = {
  "about": "The coin doesn't claim to be software and links no code: an idea or a framing.",
  "checked_at": 1797767400000,
  "checks": 1,
  "claims_software": false,
  "class": "pure",
  "evidence": [],
  "fee_sharing": null,
  "format": "mb-substance/1",
  "label": "Pure narrative",
  "links": [
    "ExampleHolder"
  ],
  "mint": "Hh3oTaqDCKKfdBgsQEvxp9sUwyNf8x9qmKqEMLBWpump",
  "model": null,
  "next_at": null,
  "pool": null,
  "repo": null,
  "sources": [],
  "state": "done",
  "website": null,
  "website_read": null,
  "words": "Pure narrative: it doesn't claim to be software, and its own words link no GitHub repo.",
  "x_bio": "not read: there is no free access to X"
}

export const tagAi: Classes = {
  "classes": [
    {
      "alive_1h": 1,
      "alive_1h_pct": 100.0,
      "alive_24h": 0,
      "alive_24h_pct": null,
      "alive_7d": 0,
      "buyers": 0,
      "class": "pure",
      "coins": 1,
      "coins_read": 0,
      "creators": 0,
      "dead_1h": 0,
      "dead_24h": 0,
      "dying_1h": 0,
      "dying_24h": 0,
      "graduated": 1,
      "known_1h": 1,
      "known_24h": 0,
      "known_7d": 0,
      "label": "Pure narrative",
      "participation": 0
    },
    {
      "alive_1h": 0,
      "alive_1h_pct": null,
      "alive_24h": 0,
      "alive_24h_pct": null,
      "alive_7d": 0,
      "buyers": 0,
      "class": "claims_no_code",
      "coins": 0,
      "coins_read": 0,
      "creators": 0,
      "dead_1h": 0,
      "dead_24h": 0,
      "dying_1h": 0,
      "dying_24h": 0,
      "graduated": 0,
      "known_1h": 0,
      "known_24h": 0,
      "known_7d": 0,
      "label": "Claims software, no code counted",
      "participation": 0
    },
    {
      "alive_1h": 0,
      "alive_1h_pct": 0.0,
      "alive_24h": 0,
      "alive_24h_pct": 0.0,
      "alive_7d": 0,
      "buyers": 0,
      "class": "code",
      "coins": 1,
      "coins_read": 0,
      "creators": 0,
      "dead_1h": 1,
      "dead_24h": 1,
      "dying_1h": 0,
      "dying_24h": 0,
      "graduated": 1,
      "known_1h": 1,
      "known_24h": 1,
      "known_7d": 1,
      "label": "Links a repo with code",
      "participation": 0
    },
    {
      "alive_1h": 1,
      "alive_1h_pct": 100.0,
      "alive_24h": 0,
      "alive_24h_pct": null,
      "alive_7d": 0,
      "buyers": 0,
      "class": "developer",
      "coins": 1,
      "coins_read": 0,
      "creators": 0,
      "dead_1h": 0,
      "dead_24h": 0,
      "dying_1h": 0,
      "dying_24h": 0,
      "graduated": 1,
      "known_1h": 1,
      "known_24h": 0,
      "known_7d": 0,
      "label": "Its project names this coin",
      "participation": 0
    }
  ],
  "days": 30,
  "definitions": [
    {
      "about": "The coin doesn't claim to be software and links no code: an idea or a framing.",
      "class": "pure",
      "label": "Pure narrative"
    },
    {
      "about": "The coin claims to be software, but no code of its own was found.",
      "class": "claims_no_code",
      "label": "Claims software, no code counted"
    },
    {
      "about": "A linked repo has real code, but nothing from the project names this coin: it may only use the project's name.",
      "class": "code",
      "label": "Links a repo with code"
    },
    {
      "about": "A linked repo has real code, and the project itself names this coin's mint.",
      "class": "developer",
      "label": "Its project names this coin"
    }
  ],
  "format": "mb-substance-classes/1",
  "pump": {
    "classes": [
      {
        "alive_1h": 1,
        "alive_1h_pct": 50.0,
        "alive_24h": 0,
        "alive_24h_pct": 0.0,
        "alive_7d": 0,
        "buyers": 0,
        "class": "pure",
        "coins": 2,
        "coins_read": 0,
        "creators": 0,
        "dead_1h": 1,
        "dead_24h": 1,
        "dying_1h": 0,
        "dying_24h": 0,
        "graduated": 2,
        "known_1h": 2,
        "known_24h": 1,
        "known_7d": 1,
        "label": "Pure narrative",
        "participation": 0
      },
      {
        "alive_1h": 0,
        "alive_1h_pct": null,
        "alive_24h": 0,
        "alive_24h_pct": null,
        "alive_7d": 0,
        "buyers": 0,
        "class": "claims_no_code",
        "coins": 0,
        "coins_read": 0,
        "creators": 0,
        "dead_1h": 0,
        "dead_24h": 0,
        "dying_1h": 0,
        "dying_24h": 0,
        "graduated": 0,
        "known_1h": 0,
        "known_24h": 0,
        "known_7d": 0,
        "label": "Claims software, no code counted",
        "participation": 0
      },
      {
        "alive_1h": 0,
        "alive_1h_pct": 0.0,
        "alive_24h": 0,
        "alive_24h_pct": 0.0,
        "alive_7d": 0,
        "buyers": 0,
        "class": "code",
        "coins": 1,
        "coins_read": 0,
        "creators": 0,
        "dead_1h": 1,
        "dead_24h": 1,
        "dying_1h": 0,
        "dying_24h": 0,
        "graduated": 1,
        "known_1h": 1,
        "known_24h": 1,
        "known_7d": 1,
        "label": "Links a repo with code",
        "participation": 0
      },
      {
        "alive_1h": 1,
        "alive_1h_pct": 100.0,
        "alive_24h": 0,
        "alive_24h_pct": null,
        "alive_7d": 0,
        "buyers": 0,
        "class": "developer",
        "coins": 1,
        "coins_read": 0,
        "creators": 0,
        "dead_1h": 0,
        "dead_24h": 0,
        "dying_1h": 0,
        "dying_24h": 0,
        "graduated": 1,
        "known_1h": 1,
        "known_24h": 0,
        "known_7d": 0,
        "label": "Its project names this coin",
        "participation": 0
      }
    ],
    "unchecked": 1
  },
  "slug": "ai",
  "sources": [
    "github",
    "solana"
  ],
  "survival": "Alive: 50% or more of the pool's starting SOL kept; dying: 10% to 50%; dead: under 10%. Known: coins whose pool was read at that time.",
  "tag": {
    "color": "#8b5cf6",
    "label": "AI & agents",
    "parent": null,
    "slug": "ai"
  },
  "unchecked": 1,
  "words": "Of 3 coins tagged AI & agents checked in the last 30 days: 1 is a pure narrative, 0 claim software with no code counted, 1 links a repo with code and 1 is named by its project."
}

/** A coin the brain read but hasn't checked yet. */
export const pending = (mint: string): Substance => ({
  format: 'mb-substance/1',
  mint,
  state: 'pending',
  class: null,
  label: null,
  about: null,
  words: 'Not checked yet: the brain checks coins with real trading once it has read what they’re about, newest first.',
  repo: null,
  fee_sharing: null,
  model: null,
  checked_at: null,
  evidence: [],
  sources: [],
})
