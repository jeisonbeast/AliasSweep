# AliasSweep

Sort a mailbox by **who sent the mail** and **which alias they sent it to**, then
unsubscribe and clear it out in bulk. A local desktop app for macOS, Windows and
Linux. Built for people with hundreds or thousands of email aliases.

![AliasSweep](docs/screenshot-light.png)

## What it does

- **Groups mail by service.** Everything from `mailer.netflix.com`, `info.netflix.com`
  and so on appears as one service, Netflix.
- **Shows every alias a service knows you by.** Three Netflix accounts on three
  aliases show up as three rows, each with its own count, unsubscribe and Trash.
  A filter lists only the services that write to several aliases.
- **Unsubscribes for you**, per alias, per service, or for many services at once:
  1. one-click unsubscribe (RFC 8058) where the sender supports it, no browser needed;
  2. otherwise an unsubscribe email sent from your own mailbox;
  3. otherwise it hands you the sender's unsubscribe page to open.
- **Moves mail to Trash** on the server, so a mistake can be undone from your mail app.
- **Understands SimpleLogin**, hosted and self-hosted. It reads the real sender and
  the alias from SimpleLogin's headers. Link an API key (optional) and it also shows
  which aliases are on or off and can turn an alias off at the source.
- **Works with any IMAP mailbox**: Proton Mail Bridge, Gmail, iCloud, Fastmail, your own server.

## Privacy

- No account, no cloud, no telemetry. The app talks to your mail server, to
  senders' unsubscribe addresses when you ask it to, and to SimpleLogin if you link it.
- Only message **headers** are downloaded. Bodies and attachments are never read.
- Passwords and API keys are stored in the operating system keychain (Keychain,
  Windows Credential Manager, Secret Service), never in the database.
- The index is a SQLite file in the app's data folder on your computer.
- With SimpleLogin, only the unsubscribe header SimpleLogin delivered is used, which
  it rewrites so your real mailbox address is not revealed to the sender.

## Install

Download an installer from the Releases page once a version is tagged, or build it yourself:

```sh
# needs Node 24 or newer and Rust (https://rustup.rs)
# Linux also needs: libwebkit2gtk-4.1-dev librsvg2-dev libssl-dev libdbus-1-dev
npm install
npm run tauri dev      # run it
npm run tauri build    # make an installer for this computer
```

Builds are not code-signed yet, so macOS and Windows will warn on first launch.

### Setting up a mailbox

| Service | What to enter |
| --- | --- |
| Proton Mail | Run Proton Mail Bridge, pick "Proton Mail Bridge" in the app, and use the username and **Bridge password** that Bridge shows. |
| Gmail | Turn on IMAP and create an **app password** (needs 2-Step Verification). |
| iCloud, Fastmail | Use an app-specific password. |
| Anything else | IMAP and SMTP server names from your provider. |

## Project layout

```
crates/core   Rust library: IMAP sync, header parsing, grouping, Trash, unsubscribe, SimpleLogin
src-tauri     Desktop shell (Tauri 2): commands, keychain, window
src           Interface (React + TypeScript, no UI framework)
scripts       fake_imap.py, a tiny IMAP server for the end-to-end test
```

`npm run dev` alone opens the interface in a browser with sample data, which is
handy when working on the design.

### Tests

```sh
python3 scripts/fake_imap.py 11143 &
ALIASSWEEP_TEST_IMAP=11143 cargo test -p aliassweep-core
```

## Good to know

- "Several copies" views such as Gmail's All Mail and Proton's Labels are skipped by
  default so mail isn't counted twice. Choose folders per mailbox in its settings.
- Gmail sign-in uses an app password; Google sign-in (OAuth) is not built yet.
- A service is identified by the sender's domain, so two brands that send from the
  same domain appear together.

## License

MIT
