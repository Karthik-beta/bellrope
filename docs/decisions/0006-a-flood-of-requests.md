# ADR-0006: A flood of requests on the free plan

**Status:** Proposed
**Date:** 28 December 2026
**Governs:** `/telegram` and `/pager/` in `crates/cloudflare/`, `docs/guides/install.md`

## Context

A stranger who floods the bot or the Worker can use up the free plan, and alerts stop until midnight UTC (THR-8, FAIL-10). From Cloudflare's documentation, read on 28 December 2026:

- The free plan has [100,000 requests a day](https://developers.cloudflare.com/workers/platform/limits/#daily-requests), about 1.2 a second, and [100,000 Durable Object requests](https://developers.cloudflare.com/durable-objects/platform/pricing/). After the first, Cloudflare answers with error 1027.
- [Only requests that hit a Worker count](https://developers.cloudflare.com/workers/platform/pricing/#fine-print). A 401, 404 or 429 from our code counts. A wrong secret reaches no Durable Object. A text to the bot costs one request of each kind.
- A [rate limiting binding](https://developers.cloudflare.com/workers/runtime-apis/bindings/rate-limit/) runs inside the Worker, so what it refuses has already counted. It is approximate, separate in each location, over 10 or 60 seconds. The page doesn't say which plans have it.
- A WAF block [ends the request before later steps](https://developers.cloudflare.com/waf/feature-interoperability/). That it then doesn't count is **our reading** of these pages; none says so outright. Test it first.
- Rules need an own domain: yours [don't apply to workers.dev](https://developers.cloudflare.com/workers/configuration/routing/workers-dev/). The free plan has [5 custom rules](https://developers.cloudflare.com/waf/custom-rules/) and [1 rate limiting rule](https://developers.cloudflare.com/waf/rate-limiting-rules/#availability), which matches on the path, counts by IP over 10 seconds and blocks for 10. [DDoS protection](https://developers.cloudflare.com/ddos-protection/about/) is on every plan, with no promise about a flood this small.

## Options

| Option | Cost | Doesn't stop |
| --- | --- | --- |
| 1. Do nothing, and document it | A paragraph | Any flood |
| 2. Rate limiting binding | Code, tests, configuration | Using up Worker requests. It can only save object requests |
| 3. WAF rules on an own domain, with workers.dev off | A domain, and setup by each installer | A stranger writing to the bot, whose requests come from Telegram. A flood from many addresses, within the rate limit |
| 4. A secret path or a hard-to-guess name | A changed address everywhere | A wrong path still counts. Nothing stops a flood through the bot, or from someone who has the address. A custom domain's name [can be public](https://developers.cloudflare.com/workers/configuration/routing/custom-domains/) |
| 5. [Paid plan](https://developers.cloudflare.com/workers/platform/pricing/) | From $5 a month. 10 million requests a month, then $0.30 a million; objects 1 million, then $0.15 | The flood itself: it becomes a bill. A [spending limit](https://developers.cloudflare.com/workers/platform/spend-management/) stops alerts again |

For option 3, a custom rule could block `/telegram` from outside [Telegram's address ranges](https://core.telegram.org/bots/webhooks), which may change. A rate limit on that path would count Telegram as a few senders and could block real button presses.

## Decision

Proposed, not decided: options 1 and 5. Say in the install guide what a flood does, and that whoever depends on Bellrope takes the paid plan. Build no limiter. Offer option 3 later, to people who have a domain and see such traffic.

## Reason

No free option stops a stranger who writes to the bot, which is what THR-8 names. The paid plan keeps alerts going through a flood: 30 million bot messages in a month would add about $6 for Worker requests and $4.35 for object requests, before CPU time and duration.

**Against it:** Bellrope is meant to run for nothing, and a paragraph protects nobody who keeps the free plan. A paid plan can cost more than expected, and other limits still exist. If strangers scanning the address turn out to be the real flood, option 3 stops more of it than any code.

## Consequences

- Nothing is built or deployed by this record. The risk in THR-8 stays.
- The heartbeat [can go on](../failures.md) when only Worker requests run out, so it may not warn. Senders still check until someone answers.
