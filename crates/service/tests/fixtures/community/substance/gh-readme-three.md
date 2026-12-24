# three.ws

<!-- mcp-name: io.github.example-dev/three.ws -->                  
  
[**Website**](https://three.ws) · [**Docs**](https://three.ws/docs) · [**Changelog**](https://three.ws/changelog) · [**X**](https://x.com/trythreews) · [**GitHub**](https://github.com/example-dev/three.ws) · [**$THREE on pump.fun**](https://pump.fun/FeMbDoX7R1Psc4GEcvJdsbNbZA3bfztcyDCatJVJpump)

[![3D models forged](https://img.shields.io/badge/dynamic/json?url=https%3A%2F%2Fthree.ws%2Fapi%2Fhome-stats&query=%24.forge_models&label=3D%20models%20forged&color=7057ff)](https://three.ws/forge) [![agents](https://img.shields.io/badge/dynamic/json?url=https%3A%2F%2Fthree.ws%2Fapi%2Fhome-stats&query=%24.agents&label=agents%20created&color=7057ff)](https://three.ws/discover) [![site](https://img.shields.io/website?url=https%3A%2F%2Fthree.ws&label=three.ws)](https://three.ws) [![npm](https://img.shields.io/npm/v/%40three-ws%2Fsdk?label=%40three-ws%2Fsdk)](https://www.npmjs.com/package/@three-ws/sdk) [![npm](https://img.shields.io/npm/v/%40three-ws%2Fmcp-server?label=%40three-ws%2Fmcp-server)](https://www.npmjs.com/package/@three-ws/mcp-server) [![MCP Registry](https://img.shields.io/badge/MCP_Registry-io.github.example-dev-blue)](https://registry.modelcontextprotocol.io/?q=io.github.example-dev) [![x402scan](https://img.shields.io/badge/x402scan-listed-green)](https://www.x402scan.com/server/17cbd874-52ac-4920-a020-b22ff2489a07) [![License: Apache 2.0](https://img.shields.io/badge/license-Apache--2.0-blue)](LICENSE) [![good first issues](https://img.shields.io/github/issues/example-dev/three.ws/good%20first%20issue?label=good%20first%20issues&color=7057ff)](https://github.com/example-dev/three.ws/labels/good%20first%20issue)

[![SPONSORED BY E2B FOR STARTUPS](https://img.shields.io/badge/SPONSORED%20BY-E2B%20FOR%20STARTUPS-ff3001?style=for-the-badge&labelColor=black)](https://e2b.dev/startups)

**English** | [简体中文](docs/readme/README.zh-CN.md) | [日本語](docs/readme/README.ja.md) | [한국어](docs/readme/README.ko.md) | [Español](docs/readme/README.es.md) | [Português (Brasil)](docs/readme/README.pt-BR.md) | [हिन्दी](docs/readme/README.hi.md) | [Русский](docs/readme/README.ru.md)

https://github.com/user-attachments/assets/d52515d1-cb04-4dd6-98bd-fef233312dc4

**Give your AI a body.** three.ws is an open source (Apache-2.0), browser-native 3D AI agent platform. Type a prompt and [**Forge**](https://three.ws/forge) generates a textured 3D model, or drop a GLB you already have. Add an LLM brain, register on-chain, and embed anywhere: no plugins, no server uploads, no installs required.

> **Try it in 60 seconds:** open [three.ws/forge](https://three.ws/forge), type *"a brass steampunk owl, full body"*, and download the GLB. Text→3D, image→3D, and sketch→3D on a free draft tier with a free three.ws account. [Jump to the Forge section ↓](#forge-text--image-to-3d)

### Give your coding agent a 3D pipeline

Free text to 3D and rigged avatars from inside your editor, on a free three.ws account (sign in once, or set an API key). Works with **Claude Code, Claude Desktop, Cursor, VS Code, Codex, Gemini CLI and OpenCode**.

**Claude Code plugin** (skills plus the free 3D server, wired for you):

```text
/plugin marketplace add example-dev/three.ws
/plugin install three-ws-3d@three-ws
```

**Claude Code** (sign in once, then ask for a model):

```bash
claude mcp add --transport http three-ws-studio "https://three.ws/api/mcp-studio?auth=oauth"
```

Then run `/mcp` in Claude Code, pick `three-ws-studio` and choose **Authenticate**: your browser opens the three.ws sign-in (a free account). To only search the ready-made catalog without an account, add `https://three.ws/api/mcp-studio` instead.

**Any MCP client:** add `https://three.ws/api/mcp-studio` (Streamable HTTP, free, <!-- mcp-count:mcp-studio.tools -->25<!-- /mcp-count --> tools: text to 3D, image to 3D, rigged avatars, talking personas). Searching ready-made assets needs no account; making or rigging a model needs a free three.ws account (OAuth sign-in with `?auth=oauth`, or a connector key from [three.ws/dashboard/api](https://three.ws/dashboard/api) sent as `Authorization: Bearer <key>`). The steps for each app are at [three.ws/api/mcp-studio?connect](https://three.ws/api/mcp-studio?connect). Then ask your agent for *"a low-poly treasure chest as a GLB"*.

**Grok:** the same studio for Grok Bot and the xAI API is at `https://three.ws/api/mcp-grok` (`?auth=oauth` to sign in); setup in [docs/grok.md](docs/grok.md). For Grok Bot in Slack or Teams, the [3D Studio for teams](https://github.com/example-dev/three-ws-3d-studio) connector is `https://three.ws/api/mcp-studio/teams?auth=oauth`.

<details>
<summary>Copy-paste config for each client</summary>

**Claude Code** (CLI): the sign-in line above, or without an account (catalog and docs only):

```bash
claude mcp add --transport http three-ws-studio https://three.ws/api/mcp-studio
```

**Claude Desktop and claude.ai**: Settings, Connectors, Add custom connector, paste `https://three.ws/api/mcp-studio?auth=oauth`, then Connect and sign in.

**Cursor** (`~/.cursor/mcp.json`)

```json
{ "mcpServers": { "three-ws-studio": { "url": "https://three.ws/api/mcp-studio" } } }
```

**VS Code** (`.vscode/mcp.json`)

```json
{ "servers": { "three-ws-studio": { "type": "http", "url": "https://three.ws/api/mcp-studio" } } }
```

**Codex** (`~/.codex/config.toml`)

```toml
[mcp_servers.three-ws-studio]
url = "https://three.ws/api/mcp-studio"
```

**Gemini CLI** (`~/.gemini/settings.json`)

```json
{ "mcpServers": { "three-ws-studio": { "httpUrl": "https://three.ws/api/mcp-studio" } } }
```

**OpenCode** (`opencode.json`)

```json
{ "mcp": { "three-ws-studio": { "type": "remote", "url": "https://three.ws/api/mcp-studio" } } }
```

Your own library, agents and wallet need the authenticated servers: see [Install the MCP server in any client](#install-the-mcp-server-in-any-client).

</details>

> **Want to build it with us?** [Your first contribution](docs/first-contribution.md) goes from clone to open pull request in about 15 minutes, with a full worked example. Every [`good first issue`](https://github.com/example-dev/three.ws/labels/good%20first%20issue) names the file to change and the command that proves it worked. Say hello in [Discussions](https://github.com/example-dev/three.ws/discussions) or [Telegram](https://t.me/three_ws_community).

### Meet the avatar

GitHub renders a live, draggable 3D model of the three.ws avatar in this README: generated from one text prompt on [Forge](https://three.ws/forge) and embedded with [readme-3d](packages/readme-3d). [Jump to the 3D model ↓](#meet-the-avatar-in-3d)

### $THREE

`$THREE` is the native token of the three.ws ecosystem - the one and only coin of the platform.

| | |
| --- | --- |
| **Token** | `$THREE` |
| **Contract Address (CA)** | `FeMbDoX7R1Psc4GEcvJdsbNbZA3bfztcyDCatJVJpump` |
| **Network** | Solana |
| **Trade** | [pump.fun](https://pump.fun/FeMbDoX7R1Psc4GEcvJdsbNbZA3bfztcyDCatJVJpump) |
| **Explorer** | [Solscan](https://solscan.io/token/FeMbDoX7R1Psc4GEcvJdsbNbZA3bfztcyDCatJVJpump) |
| **In the product** | [/pulse](https://three.ws/pulse) (live platform economy) · [/launches](https://three.ws/launches) (launch directory) |

> Always verify the contract address above before trading. `$THREE` is the only token associated with three.ws.

---

## Table of Contents

- [What is three.ws?](#what-is-threews)
- [Key Features](#key-features)
- [Screenshots](#screenshots)
- [Forge - Text & Image to 3D](#forge-text--image-to-3d)
- [Platform Pages](#platform-pages)
- [Getting Started](#getting-started)
- [Examples](#examples)
- [Tutorials](#tutorials)
- [Architecture](#architecture)
    - [Design Docs & Specs](#design-docs--specs)
- [Tech Stack](#tech-stack)
    - [Browser Support](#browser-support)
- [Project Structure](#project-structure)
- [The Agent System](#the-agent-system)
    - [Event Bus (Agent Protocol)](#event-bus-agent-protocol)
    - [LLM Runtime](#llm-runtime)
    - [Empathy Layer](#empathy-layer)
    - [Skills](#skills)
    - [Memory](#memory)
- [Animation System](#animation-system)
- [Web Component & Embedding](#web-component--embedding)
- [Widget System](#widget-system)
- [Embed Editor](#embed-editor)
- [Pose Studio](#pose-studio)
- [Avatar Accessories & Coin Launchpad](#avatar-accessories--coin-launchpad)
- [Launchpad](#launchpad)
- [The Club](#the-club)
- [Walk & Multiplayer](#walk--multiplayer)
- [Coin Communities](#coin-communities)
- [Coin Wars & Live Events](#coin-wars--live-events)
- [City](#city)
- [Friends, Presence & Social](#friends-presence--social)
- [In-Game Economy](#in-game-economy)
- [Voice Lab & Mocap Studio](#voice-lab--mocap-studio)
- [Talk Mode & Lip-Sync](#talk-mode--lip-sync)
- [Demos Hub](#demos-hub)
- [Skill Library](#skill-library)
- [Developer SDKs](#developer-sdks)
- [API Reference](#api-reference)
- [Authentication & OAuth 2.1](#authentication--oauth-21)
- [MCP Server](#mcp-server)
- [Brain Proxy & LLM Routing](#brain-proxy--llm-routing)
- [Claude Code Integration](#claude-code-integration)
- [Install in Claude Code](#install-in-claude-code)
- [Install the MCP server in any client](#install-the-mcp-server-in-any-client)
- [Cloud Marketplaces](#cloud-marketplaces)
- [Ecosystem Directories](#ecosystem-directories)
- [IBM watsonx & Granite](#ibm-watsonx--granite)
- [x402 Payments](#x402-payments)
- [A2A - Agent-to-Agent Protocol](#a2a-agent-to-agent-protocol)
- [On-Chain Identity (ERC-8004 + Metaplex Core)](#on-chain-identity-erc-8004--metaplex-core)
- [Pump.fun Integration](#pumpfun-integration)
- [WASM Vanity Grinder](#wasm-vanity-grinder)
- [Solana Mobile (Seeker)](#solana-mobile-seeker)
- [Vision](#vision)
- [Roadmap](#roadmap)
- [Selfie Reconstruction Pipeline (Phase 1)](#selfie-reconstruction-pipeline-phase-1)
- [Voice & Persona Hub (Phase 2)](#voice--persona-hub-phase-2)
- [Livepeer Inference Network (Phase 4)](#livepeer-inference-network-phase-4)
- [News & Syndication](#news--syndication)
- [Security Hardening](#security-hardening)
- [Database Schema](#database-schema)
- [Build & Deployment](#build--deployment)
    - [Versioning & Compatibility](#versioning--compatibility)
- [Environment Variables](#environment-variables)
- [Testing](#testing)
- [FAQ & Troubleshooting](#faq--troubleshooting)
- [Community](#community)
- [Contributing](#contributing)
- [Contributors](#contributors)
- [License](#license)
- [Meet the avatar in 3D](#meet-the-avatar-in-3d)

---

## What is three.ws?

three.ws is a full-stack system for creating, deploying, and embedding 3D AI agents. It combines a WebGL model viewer, an LLM-driven agent runtime, on-chain identity contracts, and a distributable web component into one cohesive platform.

At its core, it does five things:

1. **Generate**: turns a text prompt, up to 6 photos, or a sketch into a textured, downloadable GLB via [Forge](https://three.ws/forge). Free draft tier with a free account; auto-rigging, restyling, and retexturing in the same flow.

2. **Render** - loads and validates glTF 2.0 / GLB models in WebGL 2.0 with zero server-side processing. Drag a file onto the browser and it renders instantly with full Draco, KTX2, and Meshopt decompression.

3. **Embody** - wraps any avatar with an LLM brain. The agent listens to the user, thinks with Claude, executes tools (animations, gestures, memory operations, skill calls), and expresses emotion through morph-target blending on the 3D model in real time.

4. **Register** - optionally mints the agent on-chain: as an **ERC-8004 token on any EVM chain**, or as a **Metaplex Core NFT on Solana**. Either path gives the agent a stable on-chain identity, a wallet address, signed action history, and a reputation score that cannot be forged.
