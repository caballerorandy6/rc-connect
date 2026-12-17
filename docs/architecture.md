# Architecture

```
Front desk browser ── web and data ──> Application (Rust) ──> PostgreSQL
        │                                    ↑
        │ voice (WebRTC)                     │ call events
        └──────────────> Phone system (Asterisk)
```

## The phone system is separate from the application

Asterisk holds the call routes and never asks the application where to ring. It writes each step of a call to a file. The server reads new lines every 400 ms.

If the application stops, calls still ring, connect and reach voicemail. When it returns, it continues from the last position it read. That position is saved in the same transaction as the events, so a crash cannot skip or repeat a step.

Opening hours follow the same idea. The server writes one small file per phone number with its options and the next 60 days of opening times, and Asterisk reads it on each call. If the file is missing or out of date, the phone rings: a call at the wrong time is better than a lost one.

Recording uses the same file. Asterisk plays the notice, then saves audio only while the caller is connected to a person, so the notice, the ringing and the voicemail greeting are left out.

If Asterisk restarts in the middle of a call, it logs the restart. The server closes the interrupted calls and puts those patients in the recovery inbox.

## Events first, outcome second

Call events are never edited. The outcome of a call (answered, missed, voicemail and so on) is recalculated from its events while the call is locked. Each step has a stable key, so duplicates have no effect.

The recovery task is created or closed in the same transaction as the outcome. Staff can correct an outcome, and the original is kept.

The simulator sends the same events as the real phone system, so the rest of the application cannot tell them apart.

## Permissions

A person holds one or more roles, each for a whole company or a single clinic. The server checks them on every request. A record from another clinic returns "not found", so its existence is not revealed.

Passwords use Argon2. Sessions live in PostgreSQL, only as a hash, and can be revoked.

## Money

Amounts are whole cents. An unknown cost is a missing value, not zero, and any result that depends on it is shown as "cannot be calculated".

Transaction imports are checked before saving. One invalid row stops the whole import, and importing the same file twice adds nothing.

## Error reports

Errors in the server and the web can be sent to Sentry. With no key configured, nothing is sent and the web never downloads the library.

Each report is built from an allowlist: error type, route template, code location, version and time. Error messages are dropped because a database error can quote a patient's name or phone number. There is no session recording, and a repeated error is limited so it cannot flood the account.

## Why these tools

| Choice | Reason |
|---|---|
| One server instead of several services | One transaction covers calls, tasks and payments |
| React with Vite, no server rendering | It is a private tool that does not need search engines |
| OpenAPI types generated from Rust | A change in the API that breaks the web fails at compile time |
| Job and session tables in PostgreSQL | No Redis until a measurement shows it is needed |
| coturn in the local setup | Docker rewrites audio addresses, and some calls were silent without it |

## Before production

- Temporary phone credentials per person, and a second sign-in factor
- Events sent between servers, because the phone system and the application would not share a disk
- A second phone system as backup, with failover tested
- Tests with real phone lines, desk phones and other browsers
- Retention rules for voicemail and recordings, and a legal review for health data
