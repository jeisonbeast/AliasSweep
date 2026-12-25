import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { api, errorText } from "../lib/api";
import type {
  HibpInfo,
  Account, AliasServiceKind, DeleteOptions, DeletePreview, Folder, MessagePreview, MessageRow, Security, SlInstance, Target,
  UnsubscribeResult,
} from "../lib/types";
import { day, duration, moment, n, plural, size } from "../lib/format";
import { CloseIcon } from "./Icons";

export function Modal({ title, onClose, children, wide }: { title: string; onClose: () => void; children: ReactNode; wide?: boolean }) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    // A dialog can say where the keyboard should start (the safe choice, when the other one is drastic).
    (ref.current?.querySelector<HTMLElement>("[data-autofocus]")
      ?? ref.current?.querySelector<HTMLElement>("input, button.btn-primary, button.btn-danger"))?.focus();
    return () => window.removeEventListener("keydown", onKey);
  }, []);
  return (
    <div className="scrim" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className={`modal ${wide ? "modal-wide" : ""}`} role="dialog" aria-modal="true" aria-label={title} ref={ref}>
        <header className="modal-head">
          <h2>{title}</h2>
          <button className="icon-btn" onClick={onClose} aria-label="Close"><CloseIcon /></button>
        </header>
        {children}
      </div>
    </div>
  );
}

// ---------- mailbox ----------

interface Preset {
  id: string;
  label: string;
  hint: string;
  values: Partial<Account>;
}

const PRESETS: Preset[] = [
  {
    id: "proton", label: "Proton Mail Bridge",
    hint: "Open Proton Mail Bridge and copy the username and the Bridge password it shows for this mailbox. Your normal Proton password won't work here.",
    values: { name: "Proton Mail", imapHost: "127.0.0.1", imapPort: 1143, imapSecurity: "starttls", smtpHost: "127.0.0.1", smtpPort: 1025, smtpSecurity: "starttls", acceptInvalidCerts: true },
  },
  {
    id: "gmail", label: "Gmail",
    hint: "Gmail needs an app password: Google Account, Security, 2-Step Verification, App passwords. IMAP must be on in Gmail settings.",
    values: { name: "Gmail", imapHost: "imap.gmail.com", imapPort: 993, imapSecurity: "tls", smtpHost: "smtp.gmail.com", smtpPort: 465, smtpSecurity: "tls", acceptInvalidCerts: false },
  },
  {
    id: "icloud", label: "iCloud",
    hint: "Use an app-specific password from account.apple.com.",
    values: { name: "iCloud", imapHost: "imap.mail.me.com", imapPort: 993, imapSecurity: "tls", smtpHost: "smtp.mail.me.com", smtpPort: 587, smtpSecurity: "starttls", acceptInvalidCerts: false },
  },
  {
    id: "fastmail", label: "Fastmail",
    hint: "Use an app password from Fastmail's Privacy and Security settings.",
    values: { name: "Fastmail", imapHost: "imap.fastmail.com", imapPort: 993, imapSecurity: "tls", smtpHost: "smtp.fastmail.com", smtpPort: 465, smtpSecurity: "tls", acceptInvalidCerts: false },
  },
  { id: "other", label: "Other", hint: "Any mail service that offers IMAP works. Your provider's help pages list the server names.", values: { name: "" } },
];

const BLANK: Account = {
  id: 0, name: "", email: "", username: "", imapHost: "", imapPort: 993, imapSecurity: "tls",
  smtpHost: "", smtpPort: 465, smtpSecurity: "tls", acceptInvalidCerts: false,
};

const SECURITY: [Security, string][] = [["tls", "TLS"], ["starttls", "STARTTLS"], ["none", "None"]];

export function AccountDialog({ account, onClose, onSaved, onRemoved, onRescan }: {
  account: Account | null;
  onClose: () => void;
  onRescan: (account: Account) => void;
  onSaved: (id: number, isNew: boolean) => void;
  onRemoved: () => void;
}) {
  const editing = !!account;
  const [preset, setPreset] = useState(editing ? "other" : "proton");
  const [form, setForm] = useState<Account>(account ?? { ...BLANK, ...PRESETS[0].values });
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [folders, setFolders] = useState<Folder[]>([]);
  const [advanced, setAdvanced] = useState(editing);
  const [removing, setRemoving] = useState(false);
  const set = (patch: Partial<Account>) => setForm((f) => ({ ...f, ...patch }));

  useEffect(() => {
    if (account) api.listFolders(account.id).then(setFolders).catch(() => {});
  }, [account?.id]);

  const pick = (p: Preset) => {
    setPreset(p.id);
    setForm((f) => ({ ...BLANK, email: f.email, username: f.username, ...p.values }));
    setAdvanced(p.id === "other");
  };

  const save = async () => {
    setError("");
    if (!form.email.includes("@")) return setError("Enter the mailbox's email address.");
    if (!form.imapHost.trim()) return setError("Enter the IMAP server.");
    setBusy(true);
    try {
      const email = form.email.trim();
      const payload = {
        ...form, email, name: form.name.trim() || email, username: form.username.trim() || email,
        imapHost: form.imapHost.trim(), smtpHost: form.smtpHost.trim(),
      };
      const id = await api.saveAccount(payload, password || null);
      onSaved(id, !editing);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };

  const remove = async () => {
    if (!account) return;
    // Ask once more: one stray click shouldn't drop a mailbox and everything scanned from it.
    if (!removing) return setRemoving(true);
    try {
      await api.deleteAccount(account.id);
      onRemoved();
    } catch (e) {
      setError(errorText(e));
    }
  };

  const toggleFolder = async (f: Folder) => {
    setFolders((list) => list.map((x) => (x.id === f.id ? { ...x, enabled: !f.enabled } : x)));
    await api.setFolderEnabled(f.id, !f.enabled).catch(() => {});
  };

  const hint = PRESETS.find((p) => p.id === preset)?.hint;

  return (
    <Modal title={editing ? `${account!.name} settings` : "Add a mailbox"} onClose={onClose} wide={editing}>
      <div className="modal-body">
        {!editing && (
          <div className="chips" role="group" aria-label="Mail service">
            {PRESETS.map((p) => (
              <button key={p.id} className={`chip ${preset === p.id ? "is-on" : ""}`} onClick={() => pick(p)}>{p.label}</button>
            ))}
          </div>
        )}
        {!editing && hint && <p className="hint">{hint}</p>}

        <div className="grid2">
          <Field label="Email address">
            <input value={form.email} onChange={(e) => set({ email: e.target.value })} placeholder="you@example.com" autoComplete="off" spellCheck={false} />
          </Field>
          <Field label="Name shown in the sidebar">
            <input value={form.name} onChange={(e) => set({ name: e.target.value })} placeholder="Personal" />
          </Field>
          <Field label="Username">
            <input value={form.username} onChange={(e) => set({ username: e.target.value })} placeholder="Same as email if left empty" autoComplete="off" spellCheck={false} />
          </Field>
          <Field label={editing ? "Password (leave empty to keep)" : "Password"}>
            <input type="password" value={password} onChange={(e) => setPassword(e.target.value)} autoComplete="off" />
          </Field>
        </div>

        <button className="link" onClick={() => setAdvanced(!advanced)} aria-expanded={advanced}>
          {advanced ? "Hide server settings" : "Server settings"}
        </button>
        {advanced && (
          <div className="grid3">
            <Field label="IMAP server"><input value={form.imapHost} onChange={(e) => set({ imapHost: e.target.value })} spellCheck={false} /></Field>
            <Field label="Port"><input inputMode="numeric" value={form.imapPort} onChange={(e) => set({ imapPort: Number(e.target.value) || 0 })} /></Field>
            <Field label="Security">
              <select value={form.imapSecurity} onChange={(e) => set({ imapSecurity: e.target.value as Security })}>
                {SECURITY.map(([v, l]) => <option key={v} value={v}>{l}</option>)}
              </select>
            </Field>
            <Field label="SMTP server (for unsubscribe emails)"><input value={form.smtpHost} onChange={(e) => set({ smtpHost: e.target.value })} spellCheck={false} /></Field>
            <Field label="Port"><input inputMode="numeric" value={form.smtpPort} onChange={(e) => set({ smtpPort: Number(e.target.value) || 0 })} /></Field>
            <Field label="Security">
              <select value={form.smtpSecurity} onChange={(e) => set({ smtpSecurity: e.target.value as Security })}>
                {SECURITY.map(([v, l]) => <option key={v} value={v}>{l}</option>)}
              </select>
            </Field>
            <label className="checkline span3">
              <input type="checkbox" checked={form.acceptInvalidCerts} onChange={(e) => set({ acceptInvalidCerts: e.target.checked })} />
              Accept a self-signed certificate (needed for Proton Mail Bridge; leave off otherwise)
            </label>
          </div>
        )}

        {editing && folders.length > 0 && (
          <>
            <h3 className="sub-title">Folders to scan</h3>
            <ul className="folders">
              {folders.map((f) => (
                <li key={f.id}>
                  <label className="checkline">
                    <input type="checkbox" checked={f.enabled} onChange={() => toggleFolder(f)} />
                    <span className="folder-name">{f.name}</span>
                    {f.enabled && f.messages > 0 && <span className="folder-count">{n(f.messages)}</span>}
                  </label>
                </li>
              ))}
            </ul>
            <p className="hint">Changes apply the next time you check for new mail.</p>
            <h3 className="sub-title">Start over</h3>
            <p className="hint">
              Reads every message in this mailbox again with the current rules. Useful after an update that
              understands more senders or alias services. Your marks, merges, names and unsubscribe history are kept.
            </p>
            <button className="btn btn-left-self" onClick={() => onRescan(account!)} disabled={busy}>Rescan from scratch</button>
          </>
        )}

        {error && <p className="error" role="alert">{error}</p>}
      </div>
      {removing && (
        <p className="notice notice-warn modal-alert" role="alert">
          Remove {account!.name} from AliasSweep? Its saved password and what was scanned from it are forgotten.
          Nothing in the mailbox itself is touched.
        </p>
      )}
      <footer className="modal-foot">
        {editing && (
          <button className="btn btn-danger btn-left" onClick={remove} disabled={busy}>
            {removing ? "Yes, remove it" : "Remove mailbox"}
          </button>
        )}
        <button className="btn" onClick={onClose}>Cancel</button>
        <button className="btn btn-primary" onClick={save} disabled={busy}>
          {busy ? "Signing in" : editing ? "Save changes" : "Add mailbox"}
        </button>
      </footer>
    </Modal>
  );
}

function Field({ label, children }: { label: string; children: ReactNode }) {
  return (
    <label className="field">
      <span>{label}</span>
      {children}
    </label>
  );
}

// ---------- alias services: SimpleLogin and addy.io ----------

const SERVICES: Record<AliasServiceKind, { label: string; url: string; keyHint: string; pace: string }> = {
  simplelogin: {
    label: "SimpleLogin", url: "https://app.simplelogin.io",
    keyHint: "API key (SimpleLogin, Settings, API Keys)",
    pace: "SimpleLogin lets an app read about 1,000 aliases a minute, so a large account takes a few minutes.",
  },
  addy: {
    label: "addy.io", url: "https://app.addy.io",
    keyHint: "API key (addy.io, Settings, API Keys)",
    pace: "addy.io allows 60 requests a minute. The app stays under that, reading 100 aliases at a time.",
  },
};

export function SimpleLoginDialog({ instances, onClose, onChanged, onRefresh }: {
  instances: SlInstance[];
  onClose: () => void;
  onChanged: () => void;
  onRefresh: (id: number) => Promise<void>;
}) {
  const [kind, setKind] = useState<AliasServiceKind>("simplelogin");
  const [name, setName] = useState(SERVICES.simplelogin.label);
  const [baseUrl, setBaseUrl] = useState(SERVICES.simplelogin.url);
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  const pick = (k: AliasServiceKind) => {
    setKind(k);
    setName(SERVICES[k].label);
    setBaseUrl(SERVICES[k].url);
  };

  const add = async () => {
    setError("");
    if (!/^https?:\/\//i.test(baseUrl)) return setError("Enter the server address, starting with https://");
    setBusy(true);
    try {
      const id = await api.slSave({ id: 0, kind, name: name || SERVICES[kind].label, baseUrl, aliases: 0 }, key);
      setKey("");
      onChanged();
      await onRefresh(id);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal title="Alias services" onClose={onClose} wide>
      <div className="modal-body">
        <p className="hint">
          Linking is optional. With it, AliasSweep shows which aliases are on or off, can turn an alias off, and can
          block a sender. SimpleLogin and addy.io both work, hosted or on your own server.
        </p>
        {instances.length > 0 && (
          <ul className="instances">
            {instances.map((i) => (
              <li key={i.id}>
                <div>
                  <strong>{i.name}</strong>
                  <span>{SERVICES[i.kind]?.label ?? i.kind}, {i.baseUrl}</span>
                  <span>{plural(i.aliases, "alias", "aliases")}{i.lastSync ? `, refreshed ${day(i.lastSync, true)}` : ""}</span>
                </div>
                <button className="btn btn-small" disabled={busy} onClick={async () => { setBusy(true); await onRefresh(i.id).catch((e) => setError(errorText(e))); setBusy(false); }}>
                  Refresh aliases
                </button>
                <button className="btn btn-small btn-danger" disabled={busy} onClick={async () => { await api.slDelete(i.id); onChanged(); }}>
                  Unlink
                </button>
              </li>
            ))}
          </ul>
        )}
        <h3 className="sub-title">{instances.length ? "Link another" : "Link an account"}</h3>
        <div className="chips" role="group" aria-label="Alias service">
          {(Object.keys(SERVICES) as AliasServiceKind[]).map((k) => (
            <button key={k} className={`chip ${kind === k ? "is-on" : ""}`} onClick={() => pick(k)}>{SERVICES[k].label}</button>
          ))}
        </div>
        <div className="grid2">
          <Field label="Name"><input value={name} onChange={(e) => setName(e.target.value)} /></Field>
          <Field label="Server address">
            <input value={baseUrl} onChange={(e) => setBaseUrl(e.target.value)} spellCheck={false} />
          </Field>
          <label className="field span2">
            <span>{SERVICES[kind].keyHint}</span>
            <input type="password" value={key} onChange={(e) => setKey(e.target.value)} autoComplete="off" />
          </label>
        </div>
        <p className="hint">Running your own server? Put its address in place of the default. {SERVICES[kind].pace}</p>
        {error && <p className="error" role="alert">{error}</p>}
      </div>
      <footer className="modal-foot">
        <button className="btn" onClick={onClose}>Done</button>
        <button className="btn btn-primary" onClick={add} disabled={busy || !key}>{busy ? "Working" : "Link account"}</button>
      </footer>
    </Modal>
  );
}

// ---------- confirmations and results ----------

const AGES: [number, string][] = [[1, "1 month"], [3, "3 months"], [6, "6 months"], [12, "1 year"], [24, "2 years"], [36, "3 years"], [60, "5 years"]];
const NEWEST = [1, 3, 5, 10, 25, 50, 100];

/** The moment `months` months before now, in seconds. */
function monthsAgo(months: number): number {
  const d = new Date();
  d.setMonth(d.getMonth() - months);
  return Math.floor(d.getTime() / 1000);
}

/**
 * Confirms a move to Trash and lets it be narrowed: all of it, only old mail,
 * or everything but the newest few. The count shown is worked out by the app
 * for the exact choice, so the button says what will really happen.
 */
export function ConfirmDelete({ label, accountId, targets, spareDefault, onClose, onConfirm }: {
  label: string;
  accountId: number | null;
  targets: Target[];
  /** Whether mail from services marked "keep" is left alone unless the user says otherwise. */
  spareDefault: boolean;
  onClose: () => void;
  onConfirm: (options: DeleteOptions, what: string) => void;
}) {
  const [mode, setMode] = useState<"all" | "older" | "newest">("all");
  const [months, setMonths] = useState(12);
  const [keep, setKeep] = useState(5);
  const [spare, setSpare] = useState(spareDefault);
  const [preview, setPreview] = useState<DeletePreview | null>(null);
  const [failed, setFailed] = useState("");
  // The cutoff is fixed when the choice is made, so the count shown and the move agree.
  const options = useMemo<DeleteOptions>(() => ({
    before: mode === "older" ? monthsAgo(months) : null,
    keepNewest: mode === "newest" ? keep : null,
    spareKept: spare,
  }), [mode, months, keep, spare]);

  useEffect(() => {
    let live = true;
    api.previewDelete(accountId, targets, options)
      .then((p) => { if (live) { setPreview(p); setFailed(""); } })
      .catch((e) => { if (live) setFailed(errorText(e)); });
    return () => { live = false; };
  }, [options]);

  const several = targets.length > 1;
  const what = mode === "older" ? `older than ${AGES.find((a) => a[0] === months)?.[1]}`
    : mode === "newest" ? `except the newest ${keep}${several ? " in each" : ""}` : "";
  const count = preview?.selected ?? 0;
  const freed = preview ? size(preview.bytes) : "";
  return (
    <Modal title={`Move mail from ${label} to Trash`} onClose={onClose}>
      <div className="modal-body">
        <div className="choices" role="radiogroup" aria-label="Which emails">
          <label className="choice">
            <input type="radio" name="which" checked={mode === "all"} onChange={() => setMode("all")} />
            <span>All of it</span>
          </label>
          <label className="choice">
            <input type="radio" name="which" checked={mode === "older"} onChange={() => setMode("older")} />
            <span>Only mail older than</span>
            <select value={months} aria-label="Older than" onFocus={() => setMode("older")}
              onChange={(e) => { setMonths(Number(e.target.value)); setMode("older"); }}>
              {AGES.map(([m, text]) => <option key={m} value={m}>{text}</option>)}
            </select>
          </label>
          <label className="choice">
            <input type="radio" name="which" checked={mode === "newest"} onChange={() => setMode("newest")} />
            <span>Everything except the newest</span>
            <select value={keep} aria-label="How many to leave" onFocus={() => setMode("newest")}
              onChange={(e) => { setKeep(Number(e.target.value)); setMode("newest"); }}>
              {NEWEST.map((v) => <option key={v} value={v}>{v}</option>)}
            </select>
            {several && <span>in each</span>}
          </label>
        </div>
        {preview && preview.spared > 0 && (
          <label className="checkline">
            <input type="checkbox" checked={spare} onChange={(e) => setSpare(e.target.checked)} />
            Leave the {plural(preview.spared, "email")} from services you marked Keep
          </label>
        )}
        <p className={`outcome ${preview && count === 0 ? "outcome-none" : ""}`} aria-live="polite">
          {failed ? failed
            : !preview ? "Counting"
            : count === 0 ? "No emails match this choice, so nothing would move."
            : <>
                <strong>{plural(count, "email")}</strong>
                {count < preview.total ? ` of ${n(preview.total)}` : ""} will move to Trash
                {freed ? `, about ${freed}` : ""}.
              </>}
        </p>
        <p className="hint">They go to the Trash folder of their mailbox, where your mail app can still restore them.</p>
      </div>
      <footer className="modal-foot">
        <button className="btn" onClick={onClose}>Cancel</button>
        <button className="btn btn-danger btn-solid" disabled={!preview || count === 0} onClick={() => onConfirm(options, what)}>
          {preview && count > 0 ? `Move ${plural(count, "email")} to Trash` : "Move to Trash"}
        </button>
      </footer>
    </Modal>
  );
}

/** One email, read from the mailbox just now and shown as plain text. */
export function ReadDialog({ message, onClose, onDelete }: { message: MessageRow; onClose: () => void; onDelete: () => void }) {
  const [mail, setMail] = useState<MessagePreview | null>(null);
  const [failed, setFailed] = useState("");
  useEffect(() => {
    let live = true;
    api.readMessage(message.id)
      .then((m) => { if (live) setMail(m); })
      .catch((e) => { if (live) setFailed(errorText(e)); });
    return () => { live = false; };
  }, [message.id]);
  return (
    <Modal title={mail?.subject || message.subject || "No subject"} onClose={onClose} wide>
      <div className="modal-body reader">
        <dl className="mail-head">
          <div><dt>From</dt><dd>{mail?.from || `${message.fromName} <${message.fromAddr}>`}</dd></div>
          <div><dt>To</dt><dd>{mail?.to || message.alias}</dd></div>
          <div><dt>Date</dt><dd>{moment(mail?.date || message.date)}</dd></div>
          {mail && mail.attachments.length > 0 && (
            <div><dt>Attached</dt><dd>{mail.attachments.join(", ")}</dd></div>
          )}
        </dl>
        {failed ? <p className="error" role="alert">{failed}</p>
          : !mail ? (
            <div className="mail-loading" role="status" aria-label="Reading the email">
              <span /><span /><span /><span />
            </div>
          ) : mail.text ? <pre className="mail-text">{mail.text}</pre>
            : <p className="mail-empty">This email has no text to show. It may be only pictures or an attachment.</p>}
        {mail?.truncated && <p className="hint">This is the beginning of a long email. The rest wasn't read.</p>}
      </div>
      <footer className="modal-foot">
        <span className="foot-note">Read from your mailbox just now. Nothing is saved, and no pictures or links are loaded.</span>
        <button className="btn btn-danger" onClick={onDelete}>Move to Trash</button>
        <button className="btn btn-primary" data-autofocus onClick={onClose}>Close</button>
      </footer>
    </Modal>
  );
}

/** Confirms deleting aliases at the alias service. This one can't be taken back from here, so it says so. */
export function ConfirmAliasDelete({ aliases, emails, onClose, onConfirm }: {
  aliases: string[]; emails: number; onClose: () => void; onConfirm: (alsoDelete: boolean) => void;
}) {
  const [alsoDelete, setAlsoDelete] = useState(false);
  const one = aliases.length === 1;
  return (
    <Modal title={one ? "Delete this alias?" : `Delete ${n(aliases.length)} aliases?`} onClose={onClose}>
      <div className="modal-body">
        <p>
          {one ? <><strong>{aliases[0]}</strong> is</> : <>These <strong>{n(aliases.length)} aliases</strong> are</>} deleted
          at your alias service. {one ? "It stops" : "They stop"} receiving mail for good, from everyone.
        </p>
        <p className="notice notice-warn">
          AliasSweep can't bring a deleted alias back. Your alias service may keep it in its own trash for a while,
          depending on your settings there. To pause an alias instead, turn it off.
        </p>
        {emails > 0 && (
          <label className="checkline">
            <input type="checkbox" checked={alsoDelete} onChange={(e) => setAlsoDelete(e.target.checked)} />
            Also move {one ? "its" : "their"} {plural(emails, "email")} to Trash
          </label>
        )}
      </div>
      <footer className="modal-foot">
        <button className="btn" data-autofocus onClick={onClose}>Cancel</button>
        <button className="btn btn-danger btn-solid" onClick={() => onConfirm(alsoDelete)}>
          {one ? "Delete alias" : `Delete ${n(aliases.length)} aliases`}
        </button>
      </footer>
    </Modal>
  );
}

/**
 * Have I Been Pwned: the public breach list (no key, nothing sent about the
 * user) and checking the user's own addresses (their key, one address at a time).
 */
export function HibpDialog({ info, onClose, onChanged, onCheck, onOpen }: {
  info: HibpInfo;
  onClose: () => void;
  /** The key or the list changed: read the status again. */
  onChanged: () => Promise<void>;
  /** Queue a check of every address that still needs one. */
  onCheck: () => void;
  onOpen: (url: string) => void;
}) {
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState<"" | "list" | "key">("");
  const [error, setError] = useState("");
  const run = async (what: "list" | "key", task: () => Promise<unknown>) => {
    setBusy(what);
    setError("");
    try {
      await task();
      await onChanged();
      if (what === "key") setKey("");
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy("");
    }
  };
  const rpm = info.rpm ?? 10;
  return (
    <Modal title="Have I Been Pwned" onClose={onClose} wide>
      <div className="modal-body settings">
        <section>
          <h3 className="sub-title">Services that had a data breach</h3>
          <div className="settings-row">
            <div>
              <p className="hint">
                Downloads the public list of known breaches and marks the services on it, with what was exposed and
                when. No key is needed and nothing about you or your mail is sent.
              </p>
              <p className="hint status-line">
                {info.catalog > 0
                  ? `${plural(info.catalog, "breach", "breaches")} on record${info.catalogAt ? `, updated ${day(info.catalogAt, true)}` : ""}. It refreshes itself once a week.`
                  : "Not downloaded yet."}
              </p>
            </div>
            <button className="btn" disabled={busy !== ""} onClick={() => run("list", api.hibpRefresh)}>
              {busy === "list" ? "Downloading" : info.catalog > 0 ? "Update now" : "Download the list"}
            </button>
          </div>
        </section>

        <section>
          <h3 className="sub-title">Your addresses</h3>
          <p className="hint">
            With your own API key, the app asks whether each of your addresses appears in a breach. Each address is
            sent to Have I Been Pwned on its own, with your key. Nothing else is sent, and the key is kept in your
            system keychain.
          </p>
          {info.hasKey ? (
            <>
              <div className="settings-row">
                <div>
                  <strong>{info.plan || "Your key"} is connected</strong>
                  <p className="hint">{plural(rpm, "search", "searches")} a minute on this plan. The app keeps to that pace.</p>
                </div>
                <button className="btn" disabled={busy !== ""} onClick={() => run("key", api.hibpForgetKey)}>Remove key</button>
              </div>
              <div className="settings-row">
                <div>
                  <strong>
                    {info.unchecked > 0
                      ? `${plural(info.unchecked, "address", "addresses")} to check`
                      : `All ${plural(info.addresses, "address", "addresses")} checked`}
                  </strong>
                  <p className="hint">
                    {info.unchecked > 0
                      ? `About ${duration(Math.ceil(info.unchecked / rpm) * 63)} at this pace. It runs as a task you can stop, and it picks up where it left off, even after closing the app.`
                      : "Addresses are checked again when the last check is more than a week old."}
                    {info.breached > 0 ? ` ${plural(info.breached, "address", "addresses")} found in a breach so far: see "In a breach" in the Aliases list.` : ""}
                  </p>
                </div>
                <button className="btn btn-primary" disabled={info.unchecked === 0} onClick={onCheck}>
                  {info.unchecked > 0 ? `Check ${n(info.unchecked)}` : "Up to date"}
                </button>
              </div>
            </>
          ) : (
            <form className="key-row" onSubmit={(e) => { e.preventDefault(); run("key", () => api.hibpSaveKey(key)); }}>
              <label className="field">
                <span>API key</span>
                <input type="password" value={key} onChange={(e) => setKey(e.target.value)} placeholder="Paste your key"
                  autoComplete="off" spellCheck={false} />
              </label>
              <button className="btn btn-primary" type="submit" disabled={busy !== "" || !key.trim()}>
                {busy === "key" ? "Checking" : "Connect"}
              </button>
            </form>
          )}
          {error && <p className="error" role="alert">{error}</p>}
        </section>
      </div>
      <footer className="modal-foot">
        <span className="foot-note">
          Breach data comes from{" "}
          <button className="link" onClick={() => onOpen("https://haveibeenpwned.com/")}>Have I Been Pwned</button>.
          Keys are sold at{" "}
          <button className="link" onClick={() => onOpen("https://haveibeenpwned.com/API/Key")}>haveibeenpwned.com/API/Key</button>.
        </span>
        <button className="btn btn-primary" data-autofocus onClick={onClose}>Done</button>
      </footer>
    </Modal>
  );
}

/** Offered at launch when the app was closed with tasks still to do. */
export function ResumeDialog({ tasks, onResume, onDiscard }: { tasks: string[]; onResume: () => void; onDiscard: () => void }) {
  return (
    <Modal title={tasks.length === 1 ? "A task was left unfinished" : `${n(tasks.length)} tasks were left unfinished`} onClose={onDiscard}>
      <div className="modal-body">
        <p>AliasSweep closed before {tasks.length === 1 ? "this was" : "these were"} done. Pick up where it stopped?</p>
        <ul className="resume-list">
          {tasks.map((t, i) => <li key={i}>{t}</li>)}
        </ul>
        <p className="hint">Carrying on is safe: what was already done is skipped.</p>
      </div>
      <footer className="modal-foot">
        <button className="btn" onClick={onDiscard}>Forget them</button>
        <button className="btn btn-primary" onClick={onResume}>Carry on</button>
      </footer>
    </Modal>
  );
}

export function ConfirmUnsubscribe({ label, aliases, onClose, onConfirm }: {
  label: string; aliases: number; onClose: () => void; onConfirm: (alsoDelete: boolean) => void;
}) {
  // `aliases` counts the service-and-alias pairs that will each get their own request.
  const [alsoDelete, setAlsoDelete] = useState(false);
  return (
    <Modal title={`Unsubscribe from ${label}?`} onClose={onClose}>
      <div className="modal-body">
        <p>
          {aliases > 1 ? `That is ${n(aliases)} separate unsubscribe requests, one for each alias a service writes to. ` : ""}
          AliasSweep uses the sender's own unsubscribe option: one click where they offer it, otherwise an
          unsubscribe email from your mailbox, otherwise a link for you to open.
        </p>
        <label className="checkline">
          <input type="checkbox" checked={alsoDelete} onChange={(e) => setAlsoDelete(e.target.checked)} />
          Also move their emails to Trash
        </label>
      </div>
      <footer className="modal-foot">
        <button className="btn" onClick={onClose}>Cancel</button>
        <button className="btn btn-primary" onClick={() => onConfirm(alsoDelete)}>Unsubscribe</button>
      </footer>
    </Modal>
  );
}

export function ConfirmAliasOff({ label, aliases, onClose, onConfirm }: {
  label: string; aliases: number; onClose: () => void; onConfirm: (alsoDelete: boolean) => void;
}) {
  const [alsoDelete, setAlsoDelete] = useState(false);
  return (
    <Modal title={`Turn off ${plural(aliases, "alias", "aliases")}?`} onClose={onClose}>
      <div className="modal-body">
        <p>
          This switches off {aliases === 1 ? "the alias" : "every alias"} used with <strong>{label}</strong> at your
          alias service, without unsubscribing. An alias that is off receives nothing from anyone, and you can turn
          it back on whenever you like.
        </p>
        <label className="checkline">
          <input type="checkbox" checked={alsoDelete} onChange={(e) => setAlsoDelete(e.target.checked)} />
          Also move their emails to Trash
        </label>
      </div>
      <footer className="modal-foot">
        <button className="btn" onClick={onClose}>Cancel</button>
        <button className="btn btn-primary" onClick={() => onConfirm(alsoDelete)}>
          {aliases === 1 ? "Turn off alias" : "Turn off aliases"}
        </button>
      </footer>
    </Modal>
  );
}

export function ConfirmQuit({ tasks, onClose, onQuit }: { tasks: number; onClose: () => void; onQuit: () => void }) {
  return (
    <Modal title={`${plural(tasks, "task")} still to finish`} onClose={onClose}>
      <div className="modal-body">
        <p>
          If you close AliasSweep now, the task in progress stops where it is. Nothing is lost: mail that hasn't
          been moved yet stays where it was, and next time you open the app it offers to carry on with what is left.
        </p>
      </div>
      <footer className="modal-foot">
        <button className="btn btn-danger btn-left" onClick={onQuit}>Close anyway</button>
        <button className="btn btn-primary" onClick={onClose}>Keep working</button>
      </footer>
    </Modal>
  );
}

const STATUS_LABEL: Record<UnsubscribeResult["status"], string> = {
  done: "Unsubscribed", sent: "Email sent", open: "Needs your browser", none: "No option offered", failed: "Didn't work",
};

export function ResultsDialog({ results, onClose }: { results: UnsubscribeResult[]; onClose: () => void }) {
  const ok = results.filter((r) => r.status === "done" || r.status === "sent").length;
  const manual = results.filter((r) => r.status === "open");
  return (
    <Modal title={`Unsubscribed ${n(ok)} of ${n(results.length)}`} onClose={onClose} wide>
      <div className="modal-body">
        {manual.length > 0 && (
          <p className="hint">{plural(manual.length, "sender")} only {manual.length === 1 ? "offers" : "offer"} a web page. Open each link to finish.</p>
        )}
        <ul className="results">
          {results.map((r) => (
            <li key={r.domain + r.alias} className={`result result-${r.status}`}>
              <span className="result-dot" aria-hidden="true" />
              <div>
                <strong>{r.alias}</strong>
                <span>{r.domain}: {r.detail}</span>
              </div>
              {r.url ? (
                <button className="btn btn-small" onClick={() => api.openUrl(r.url!)}>Open link</button>
              ) : (
                <span className="result-label">{STATUS_LABEL[r.status]}</span>
              )}
            </li>
          ))}
        </ul>
      </div>
      <footer className="modal-foot">
        <button className="btn btn-primary" onClick={onClose}>Done</button>
      </footer>
    </Modal>
  );
}

// ---------- organising ----------

export function RenameDialog({ current, fallback, onClose, onSave }: {
  current: string; fallback: string; onClose: () => void; onSave: (name: string) => void;
}) {
  const [name, setName] = useState(current);
  return (
    <Modal title="Rename service" onClose={onClose}>
      <form className="modal-form" onSubmit={(e) => { e.preventDefault(); onSave(name); }}>
        <div className="modal-body">
          <label className="field">
            <span>Name</span>
            <input value={name} onChange={(e) => setName(e.target.value)} placeholder={fallback} />
          </label>
          <p className="hint">Leave it empty to go back to "{fallback}".</p>
        </div>
        <footer className="modal-foot">
          <button type="button" className="btn" onClick={onClose}>Cancel</button>
          <button type="submit" className="btn btn-primary">Save name</button>
        </footer>
      </form>
    </Modal>
  );
}

export function MergeDialog({ items, onClose, onMerge }: {
  items: { domain: string; name: string; messages: number }[];
  onClose: () => void;
  onMerge: (target: string, name: string) => void;
}) {
  const biggest = [...items].sort((a, b) => b.messages - a.messages)[0];
  const [target, setTarget] = useState(biggest.domain);
  const [name, setName] = useState(biggest.name);
  return (
    <Modal title={`Merge ${n(items.length)} services into one`} onClose={onClose}>
      <form className="modal-form" onSubmit={(e) => { e.preventDefault(); onMerge(target, name); }}>
        <div className="modal-body">
          <p>Use this when one company sends from several domains. Future mail from any of them joins the merged service, and you can separate them again later.</p>
          <ul className="folders">
            {items.map((i) => (
              <li key={i.domain}>
                <label className="checkline">
                  <input type="radio" name="merge-target" checked={target === i.domain}
                    onChange={() => { setTarget(i.domain); setName(i.name); }} />
                  <span className="folder-name">{i.name} <span className="folder-count">{i.domain}</span></span>
                  <span className="folder-count">{plural(i.messages, "email")}</span>
                </label>
              </li>
            ))}
          </ul>
          <label className="field">
            <span>Name of the merged service</span>
            <input value={name} onChange={(e) => setName(e.target.value)} />
          </label>
        </div>
        <footer className="modal-foot">
          <button type="button" className="btn" onClick={onClose}>Cancel</button>
          <button type="submit" className="btn btn-primary">Merge services</button>
        </footer>
      </form>
    </Modal>
  );
}

// ---------- alias descriptions ----------

export function DescribeDialog({ alias, current, suggestions, onClose, onSave }: {
  alias: string;
  current: string;
  suggestions: { label: string; value: string }[];
  onClose: () => void;
  onSave: (note: string) => void;
}) {
  const [note, setNote] = useState(current);
  return (
    <Modal title="Alias description" onClose={onClose}>
      <form className="modal-form" onSubmit={(e) => { e.preventDefault(); onSave(note); }}>
        <div className="modal-body">
          <p>Saved on <strong>{alias}</strong> at your alias service, where SimpleLogin shows it as the alias's note.</p>
          <label className="field">
            <span>Description</span>
            <input value={note} maxLength={200} onChange={(e) => setNote(e.target.value)} placeholder="What this alias is for" />
          </label>
          {suggestions.length > 0 && (
            <div className="chips" role="group" aria-label="Fill in">
              {suggestions.map((sug) => (
                <button type="button" key={sug.label} className={`chip ${note === sug.value ? "is-on" : ""}`}
                  onClick={() => setNote(sug.value)} title={sug.value}>
                  {sug.label}: {sug.value}
                </button>
              ))}
            </div>
          )}
        </div>
        <footer className="modal-foot">
          {current && <button type="button" className="btn btn-left" onClick={() => onSave("")}>Remove description</button>}
          <button type="button" className="btn" onClick={onClose}>Cancel</button>
          <button type="submit" className="btn btn-primary">Save description</button>
        </footer>
      </form>
    </Modal>
  );
}

export function DescribeManyDialog({ label, aliases, onClose, onRun }: {
  label: string;
  aliases: number;
  onClose: () => void;
  onRun: (style: "name" | "website" | "custom", custom: string, onlyEmpty: boolean) => void;
}) {
  const [style, setStyle] = useState<"name" | "website" | "custom">("name");
  const [custom, setCustom] = useState("");
  const [onlyEmpty, setOnlyEmpty] = useState(true);
  const options: ["name" | "website" | "custom", string, string][] = [
    ["name", "Service name", "Netflix"],
    ["website", "Website", "netflix.com"],
    ["custom", "The same text for all", ""],
  ];
  return (
    <Modal title={`Describe ${plural(aliases, "alias", "aliases")}`} onClose={onClose}>
      <form className="modal-form" onSubmit={(e) => { e.preventDefault(); onRun(style, custom, onlyEmpty); }}>
        <div className="modal-body">
          <p>
            Writes a description on each linked alias used with <strong>{label}</strong>, at your alias service. An
            alias several services write to is named after the one that sends the most.
          </p>
          <ul className="folders">
            {options.map(([value, title, example]) => (
              <li key={value}>
                <label className="checkline">
                  <input type="radio" name="describe-style" checked={style === value} onChange={() => setStyle(value)} />
                  <span className="folder-name">{title}</span>
                  {example && <span className="folder-count">for example {example}</span>}
                </label>
              </li>
            ))}
          </ul>
          {style === "custom" && (
            <label className="field">
              <span>Description</span>
              <input value={custom} maxLength={200} onChange={(e) => setCustom(e.target.value)} placeholder="What these aliases are for" />
            </label>
          )}
          <label className="checkline">
            <input type="checkbox" checked={onlyEmpty} onChange={(e) => setOnlyEmpty(e.target.checked)} />
            Leave aliases that already have a description alone
          </label>
        </div>
        <footer className="modal-foot">
          <button type="button" className="btn" onClick={onClose}>Cancel</button>
          <button type="submit" className="btn btn-primary" disabled={style === "custom" && !custom.trim()}>Describe aliases</button>
        </footer>
      </form>
    </Modal>
  );
}

// ---------- settings ----------

export function SettingsDialog({ settings, version, onClose, onChange, onReset, onCopyLog, onExport }: {
  settings: Record<string, string>;
  version: string;
  onClose: () => void;
  onChange: (key: string, value: string) => void;
  onReset: () => void;
  onCopyLog: () => Promise<boolean>;
  onExport: () => void;
}) {
  const channel = settings.update_channel === "beta" ? "beta" : "stable";
  const [confirming, setConfirming] = useState(false);
  const [copied, setCopied] = useState<"" | "yes" | "no">("");
  return (
    <Modal title="Settings" onClose={onClose} wide>
      <div className="modal-body settings">
        <section>
          <h3 className="sub-title">New mail</h3>
          <label className="field">
            <span>Check for new mail automatically</span>
            <select value={settings.auto_scan ?? "off"} onChange={(e) => onChange("auto_scan", e.target.value)}>
              <option value="off">Never, only when I press the button</option>
              <option value="launch">When the app opens</option>
              <option value="30">When the app opens, then every 30 minutes</option>
              <option value="60">When the app opens, then every hour</option>
              <option value="180">When the app opens, then every 3 hours</option>
            </select>
          </label>
        </section>

        <section>
          <h3 className="sub-title">Moving mail to Trash</h3>
          <label className="field">
            <span>Connections used at the same time</span>
            <select value={settings.move_connections ?? "3"} onChange={(e) => onChange("move_connections", e.target.value)}>
              <option value="1">1, gentlest</option>
              <option value="3">3, the usual</option>
              <option value="6">6, faster if your mail server keeps up</option>
              <option value="10">10, the most</option>
            </select>
          </label>
          <p className="hint">
            More connections move mail sooner when the server can work on them in parallel. Gmail allows 15 per
            account, shared with your other mail apps. Proton Mail Bridge handles one move at a time however many
            connections ask, so with Bridge the app never uses more than two.
          </p>
          <label className="checkline">
            <input type="checkbox" checked={settings.restart_bridge === "1"}
              onChange={(e) => onChange("restart_bridge", e.target.checked ? "1" : "0")} />
            Restart Proton Mail Bridge when it stops answering
          </label>
          <p className="hint">
            After a very large number of moves Bridge can lock up and answer nothing until it is started again.
            With this on, AliasSweep waits four minutes, then quits Bridge, opens it again and carries on with the
            move. With it off, the status line asks you to restart Bridge, and the move carries on by itself once
            you have.
          </p>
        </section>

        <section>
          <h3 className="sub-title">Sidebar</h3>
          <label className="checkline">
            <input type="checkbox" checked={settings.hide_stats !== "1"}
              onChange={(e) => onChange("hide_stats", e.target.checked ? "0" : "1")} />
            Show "Your cleanup so far" (emails moved, unsubscribes, time saved)
          </label>
        </section>

        <section>
          <h3 className="sub-title">Updates</h3>
          <label className="field">
            <span>Which versions to install</span>
            <select value={channel} onChange={(e) => onChange("update_channel", e.target.value)}>
              <option value="stable">Finished versions only</option>
              <option value="beta">Beta versions too</option>
            </select>
          </label>
          <p className="hint">
            {channel === "beta"
              ? "You get new features early, before they are fully tested. Things may break. Switching back keeps the version you have until a finished version overtakes it."
              : "You get a version once it is considered finished."}
            {version ? ` You are on ${version}.` : ""}
          </p>
        </section>

        <section>
          <h3 className="sub-title">Your list as a file</h3>
          <div className="settings-row">
            <div>
              <strong>Export to a spreadsheet</strong>
              <p className="hint">
                Saves a CSV file to your Downloads folder with one line per service and alias: which address each
                company writes to, how many emails, their size and dates. For the mailbox chosen in the sidebar.
              </p>
            </div>
            <button className="btn" onClick={onExport}>Export</button>
          </div>
        </section>

        <section>
          <h3 className="sub-title">If something looks wrong</h3>
          <div className="settings-row">
            <div>
              <strong>Clear scanned mail and rescan</strong>
              <p className="hint">
                Stops what is running, forgets everything read from your mailboxes and reads them again. Nothing is
                deleted from your mail, and your marks, merges, names and unsubscribe history are kept.
              </p>
            </div>
            {confirming ? (
              <button className="btn btn-danger" onClick={() => { setConfirming(false); onReset(); }}>Yes, clear and rescan</button>
            ) : (
              <button className="btn" onClick={() => setConfirming(true)}>Clear and rescan</button>
            )}
          </div>
          <div className="settings-row">
            <div>
              <strong>Copy the activity log</strong>
              <p className="hint">
                What the app did recently: tasks, folder names, counts and error messages. It never contains the
                contents of your mail. Paste it into a bug report.
              </p>
            </div>
            <button className="btn" onClick={async () => setCopied((await onCopyLog()) ? "yes" : "no")}>
              {copied === "yes" ? "Copied" : copied === "no" ? "Couldn't copy" : "Copy log"}
            </button>
          </div>
        </section>
      </div>
      <footer className="modal-foot">
        <button className="btn btn-primary" onClick={onClose}>Done</button>
      </footer>
    </Modal>
  );
}

/** Shows a version's notes: plain lines, with "- " lines as a list. */
export function WhatsNewDialog({ version, notes, onClose, onInstall }: {
  version: string; notes: string; onClose: () => void; onInstall: () => void;
}) {
  // Join wrapped lines back onto the list item or paragraph they belong to.
  const items: { bullet: boolean; text: string }[] = [];
  for (const raw of notes.split("\n")) {
    const line = raw.trim();
    if (!line) continue;
    if (line.startsWith("- ")) items.push({ bullet: true, text: line.slice(2) });
    else if (items.length && raw.startsWith(" ")) items[items.length - 1].text += " " + line;
    else items.push({ bullet: false, text: line.replace(/^#+\s*/, "") });
  }
  return (
    <Modal title={`What's new in ${version}`} onClose={onClose} wide>
      <div className="modal-body">
        {items.length === 0 && <p>This version has no notes.</p>}
        <ul className="notes">
          {items.map((i, k) => <li key={k} className={i.bullet ? "" : "notes-plain"}>{i.text}</li>)}
        </ul>
      </div>
      <footer className="modal-foot">
        <button className="btn" onClick={onClose}>Not now</button>
        <button className="btn btn-primary" onClick={onInstall}>Update and restart</button>
      </footer>
    </Modal>
  );
}
