# AliasSweep

I use a different email alias for almost everything I sign up for. A few years
of that and I had more than 3,000 aliases forwarding into one inbox, sometimes
three or four of them for the same company, and no sane way to clean any of it
up. Mail apps sort by sender or by date. None of them could answer the question
I actually had: *who is writing to which alias, and how do I make it stop?*

So I built this. AliasSweep reads your mailbox, groups everything by the service
that sent it, and under each service shows every alias that service has on file
for you. From there you can unsubscribe and throw the mail away, one alias at a
time or a few hundred services in one go.

It runs on your own computer. macOS, Windows and Linux.

![Services view](docs/screenshot-light.png)

![Alias view](docs/screenshot-aliases.png)

![Tasks lined up and running](docs/screenshot-queue.png)

## What it does

- **Groups mail by service.** Mail from `mailer.netflix.com` and
  `info.netflix.com` is all just Netflix.
- **Shows every alias a service knows you by.** Three Netflix accounts on three
  aliases are three rows, each with its own count and its own buttons. One
  filter lists only the services that write to more than one alias.
- **Unsubscribes for you.** It uses whatever the sender offers, best option first:
  one-click unsubscribe, then an unsubscribe email sent from your mailbox, and
  if all they give is a web page it hands you the link.
- **Turns it around.** The alias view lists every service writing to one alias.
  An alias you only ever gave to one shop, with four senders on it, has been
  sold or leaked, and now you can see that at a glance.
- **Checks that unsubscribing worked.** If a sender keeps writing a few days
  after you unsubscribed, the service is flagged "Still mailing".
- **Lets you tidy the list as you go.** Mark a service "keep" or "done" and it
  drops out of the review list. Merge services when one company sends from
  several domains, rename them, or split a mailing platform's domain so each
  brand on it shows separately.
- **Stays out of your way.** Arrow keys walk the list, finishing one service
  opens the next, and a mark made by mistake has an Undo.
- **Keeps a tally.** The sidebar counts the emails you have thrown away and the
  unsubscribes you have sent, with a rough estimate of the time that saved you.
- **Or skips unsubscribing altogether.** When an alias belongs to a linked
  SimpleLogin or addy.io account, "Turn off alias" appears next to Unsubscribe:
  on one alias, on every alias a service uses, or on everything you ticked.
- **Doesn't make you wait.** Start a big delete and line up the next ones while
  it runs. Tasks go one after another in the background, each can be stopped,
  and the app warns you before closing with any of them unfinished.
- **Scans on its own if you want.** It can check for new mail when it opens and
  every so often after that. Connections give up after two minutes of silence,
  so a stuck server never hangs the app.
- **Moves mail to Trash**, not into the void. If you delete something by
  mistake it is still in your Trash folder.
- **Knows SimpleLogin and addy.io (AnonAddy)**, the hosted services and servers
  you run yourself. It reads the real sender and the alias from the headers they
  add. Give it an API key and it also shows which aliases are switched off, can
  switch one off for you, and can block a sender. On SimpleLogin a block applies
  to one alias; addy.io keeps one blocklist for the whole account.
- **Describes your aliases.** Put a description on an alias, or on hundreds at
  once, using the service's name, its website or your own words. It is saved at
  SimpleLogin or addy.io, so you see it there too.
- **Clears out old mail and keeps the rest.** Move only what is older than a
  year (or a month, or five years) to Trash, or everything except the newest
  few. The dialog counts what will go before you agree to it.
- **Lets you look first.** Click an email's subject to read it as plain text
  before deciding. It is fetched for that moment and not kept.
- **Finds the aliases nothing writes to.** Aliases your alias service lists
  that never show up in your mail get their own view, where you can switch
  them off or delete them, one or many.
- **Shows what takes the space.** Sort by size to find the heavy senders.
- **Leaves alone what you marked Keep.** A wide sweep skips kept services
  unless you say otherwise.
- **Remembers unfinished work.** Close the app in the middle of a long job and
  it offers to carry on next time.
- **Exports your list.** One CSV line per service and alias: a record of which
  address you gave to which company.
- **Tells you when an alias leaks.** If someone new starts writing to an alias
  that was already in use, the next scan flags it.
- **Knows who was breached.** With the public list from
  [Have I Been Pwned](https://haveibeenpwned.com/), services that had a data
  breach are marked, with what was exposed and when. Add your own HIBP API key
  and it checks each of your addresses too, at the pace your plan allows.
- **Works with any IMAP mailbox.** Proton Mail (through Bridge), Gmail, iCloud,
  Fastmail, your own server.
- **Updates itself.** When a new version is published here, the app offers to
  install it.

## Privacy

I wrote this for my own mail, so it is built the way I would want it:

- There is no account, no server of mine, and no tracking.
- It only downloads message headers. The body of an email is read in one case:
  when you click that email to look at it. It is shown as plain text, with no
  pictures or links loaded, and is not saved.
- Passwords and API keys go in your system keychain, not in a file.
- The index is a SQLite file in the app's data folder on your machine.
- For aliased mail it only uses the unsubscribe link your alias service
  delivered, which is rewritten so the sender never learns your real address.

What the app does talk to: your mail server, a sender's unsubscribe address when
you tell it to unsubscribe, SimpleLogin or addy.io if you link them, and GitHub once at
launch to see if there is a newer version. If you turn on Have I Been Pwned, it
downloads their public breach list (nothing about you is sent for that), and,
only if you add your own API key and ask it to, sends your addresses to them one
at a time to check.

## Install

Grab the installer for your system from the
[latest release](https://github.com/jeisonbeast/AliasSweep/releases/latest).

The builds are not code-signed yet. On a Mac, right-click the app and choose
Open the first time. On Windows, choose "More info" and then "Run anyway".

On Linux the AppImage can update itself. The `.deb` and `.rpm` packages can't,
so the app sends you to the download page instead.

### Setting up a mailbox

| Service | What to enter |
| --- | --- |
| Proton Mail | Run Proton Mail Bridge, pick "Proton Mail Bridge" in the app, and use the username and **Bridge password** that Bridge shows you. |
| Gmail | Turn on IMAP and create an **app password** (this needs 2-Step Verification). |
| iCloud, Fastmail | Use an app-specific password. |
| Anything else | The IMAP and SMTP server names from your provider. |

Both alias services limit how fast an app may ask them things, and AliasSweep
stays under those limits: about 1,000 aliases a minute on SimpleLogin, and 60
requests a minute on addy.io. The first alias refresh on a big account takes a
few minutes.

### Beta versions

New features land in beta versions first. To get them, open Settings in the app
and choose "Beta versions too". Betas are listed on the releases page as
pre-releases. They are less tested, so expect the odd rough edge.

## Building it yourself

```sh
# needs Node 24 or newer and Rust (https://rustup.rs)
# Linux also needs: libwebkit2gtk-4.1-dev librsvg2-dev libssl-dev
npm install
npm run tauri dev      # run it
npm run tauri build    # make an installer for this computer
```

`npm run dev` on its own opens the interface in a browser with made-up data,
which is handy when you only want to work on the design.

```
crates/core   the engine: IMAP sync, header parsing, grouping, Trash, unsubscribe, alias services
src-tauri     the desktop shell (Tauri 2): commands, keychain, updater
src           the interface (React and TypeScript)
scripts       fake_imap.py, a tiny IMAP server used by the tests
```

Tests:

```sh
python3 scripts/fake_imap.py 11143 &
python3 scripts/fake_imap.py 11147 &
ALIASSWEEP_TEST_IMAP=11143 ALIASSWEEP_TEST_IMAP_STUCK=11147 cargo test -p aliassweep-core
```

### Releasing a version

Change the version number in `src-tauri/tauri.conf.json` (and `package.json` and
the two `Cargo.toml` files to match) and push to `main`. The workflow builds
every platform, signs the update files, publishes the release, and installed
copies pick it up. This needs the repo secret `TAURI_SIGNING_PRIVATE_KEY`.

A version with a suffix, such as `0.7.0-beta.1`, is published as a pre-release
and only offered to people who chose beta versions.

## Things to know

- Gmail's All Mail and Proton's Labels are skipped by default so the same email
  isn't counted twice. You can pick folders in each mailbox's settings.
- Gmail sign-in is by app password for now.
- A service is recognised by its sender domain. Two brands that share a domain
  show up as one.

## License

MIT
