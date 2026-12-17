# RC Connect

A business phone system and call tracking in one bilingual (English/Spanish) web app, built for networks of clinics.

When a call goes unanswered, it becomes a task that someone owns until the patient gets a call back. Managers also see which campaign brought each call and how much it returned.

[Versión en español](README.es.md) · [Architecture](docs/architecture.md)

![Front desk talking to a patient, with mute, hold and transfer buttons](docs/img/call.png)

> **Status:** working local demo. Every person, clinic, phone number and amount is made up. Voice between browsers is real; nothing is connected to the public phone network.

## What it does

- **Browser phone.** A call rings on several desks at once. Answer, mute, hold, transfer and see which colleagues are available.
- **Voicemail.** After 15 seconds, the caller hears a bilingual notice for that clinic and can leave a message.
- **Opening hours and phone menu.** Each clinic sets its week and holidays. While it is closed no desk rings and the caller hears a notice. An optional menu sends billing calls to billing and tells the front desk why the patient is calling.
- **Call recording.** Off by default, and each clinic decides. Callers hear a notice first. Only people with permission can listen, and every attempt is logged. The log outlives the call it refers to.
- **Call recovery inbox.** Missed calls become tasks with an owner, a due time and a history of attempts.
- **Activity log.** One timeline of calls, callbacks, corrections, messages, files and lists viewed, recording access, sign-ins, wrong passwords, fee changes, imports and settings changes, with who did each one. Every call opens into its own step-by-step path: who answered, how long it rang and who transferred it. Managers only see their own clinics, and nobody can edit it.
- **Text messages (simulated).** Reception writes to a patient and reads the reply in the same file. Replying STOP blocks further texts. Nothing is sent: both sides live in the demo.
- **Campaign results.** Spend, net collections and return by campaign. If a cost is missing, the app says so instead of treating it as zero.
- **Permissions by company, clinic and role.** Reception only sees its own clinic. Marketing sees totals, never names or phone numbers.

![Campaign results with spend, net collected and return](docs/img/campaigns.png)

## How it is built

| Part | Technology |
|---|---|
| Server | Rust, Axum, Tokio, SQLx |
| Web | React 19, TypeScript, Vite |
| API contract | OpenAPI generated from Rust, typed client in TypeScript |
| Database | PostgreSQL 17 |
| Voice | Asterisk 22, WebRTC (JsSIP), coturn |
| Tests | cargo test, Vitest, Testing Library, Playwright, axe |

Decisions worth a look:

- **Calls survive an app outage.** Asterisk routes calls on its own and logs each step. The server reads that log and catches up when it returns.
- **Reading the same event twice changes nothing.** Events are immutable, and each call's outcome is recalculated from them.
- **A call and its task are saved in one transaction**, so a missed call cannot end up without a task.
- **Money is stored in whole cents**, and unknown values stay unknown.
- **Error reports carry no personal data.** Optional Sentry alerts are built from an allowlist: error type, route and code location. Messages, names and phone numbers are left out, and tests check it.

More detail in [docs/architecture.md](docs/architecture.md).

## Run it

You need Docker. The first start takes a few minutes.

```bash
./demo          # starts everything at http://localhost:4000
./demo stop     # stops it and keeps the data
./demo clean    # deletes this demo's database
```

To hear a call:

1. Open `http://localhost:4000` in Chrome and enter as **Lucía Ferrer**.
2. In another tab, open **Patient phone** and allow the microphone.
3. Press **Call Clínica Jacaranda** and answer in Lucía's tab. Use headphones.

To see the app with data, open **Demo controls** and press **Simulate a morning across the network**.

## Tests

You also need Rust, Node 24, pnpm and Google Chrome.

```bash
./demo test
```

This runs formatting, linting, 120 server tests, 73 component tests and 86 browser tests. They cover real audio between browsers, permissions across clinics, accessibility checks and a phone system restart in the middle of a call.

Close other demo tabs first: the browser tests reset the data and expect nobody else on the phone.

## Known limits

- Phone accounts share one demo password. Production needs a temporary credential per person.
- The demo controls have no password, so do not expose this setup to the internet.
- Audio is encrypted a few seconds after each call and deleted after 90 days. The demo key is public, so production needs its own. Other data has no retention rules yet.
- Only tested in Chrome. Desk phones and real phone lines are not connected yet.

## Author

Randy Caballero · [GitHub](https://github.com/caballerorandy6)

© 2026 Randy Caballero. Published as a portfolio project; no open-source license is granted. Voice credits are in [CREDITOS.md](voice/sonidos/CREDITOS.md).
