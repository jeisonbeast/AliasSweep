import type { Account, Activity, Progress, SlInstance, UpdateInfo } from "../lib/types";
import { duration, n, SECONDS, secondsSaved } from "../lib/format";
import { isDesktop } from "../lib/api";
import { CloseIcon, GearIcon, InboxIcon, MaskIcon, PlusIcon, StackIcon, SyncIcon } from "./Icons";

interface Props {
  accounts: Account[];
  instances: SlInstance[];
  selected: number | null;
  busy: string | null;
  progress: Progress | null;
  waiting: { id: number; label: string }[];
  onCancelWaiting: (id: number | null) => void;
  scanQueued: boolean;
  onSettings: () => void;
  hasResults: boolean;
  onShowResults: () => void;
  onSelect: (id: number | null) => void;
  onEditAccount: (a: Account | null) => void;
  onSimpleLogin: () => void;
  onSync: () => void;
  version: string;
  activity: Activity | null;
  update: UpdateInfo | null;
  onCheckUpdate: () => void;
  onInstallUpdate: () => void;
}

export function Sidebar(p: Props) {
  const pct = p.progress && p.progress.total > 0 ? Math.round((p.progress.done / p.progress.total) * 100) : null;
  return (
    <nav className="sidebar" aria-label="Mailboxes">
      <div className="brand">
        <span className="brand-mark" aria-hidden="true" />
        AliasSweep
      </div>

      <h2 className="side-heading">Mailboxes</h2>
      <button className={`side-item ${p.selected === null ? "is-active" : ""}`} onClick={() => p.onSelect(null)}>
        <StackIcon /> <span className="side-label">All mailboxes</span>
      </button>
      {p.accounts.map((a) => (
        <div key={a.id} className={`side-item ${p.selected === a.id ? "is-active" : ""}`}>
          <button className="side-main" onClick={() => p.onSelect(a.id)} title={a.email}>
            <InboxIcon /> <span className="side-label">{a.name}</span>
          </button>
          <button className="side-gear" onClick={() => p.onEditAccount(a)} aria-label={`Settings for ${a.name}`}>
            <GearIcon />
          </button>
        </div>
      ))}
      <button className="side-item side-add" onClick={() => p.onEditAccount(null)}>
        <PlusIcon /> <span className="side-label">Add mailbox</span>
      </button>

      <h2 className="side-heading">Alias services</h2>
      {p.instances.map((i) => (
        <button key={i.id} className="side-item" onClick={p.onSimpleLogin} title={i.baseUrl}>
          <MaskIcon /> <span className="side-label">{i.name}</span>
          <span className="side-count">{n(i.aliases)}</span>
        </button>
      ))}
      <button className="side-item side-add" onClick={p.onSimpleLogin}>
        <PlusIcon /> <span className="side-label">{p.instances.length ? "Manage" : "Link SimpleLogin or addy.io"}</span>
      </button>

      {p.activity && secondsSaved(p.activity) > 0 && (
        <>
          <h2 className="side-heading">Your cleanup so far</h2>
          <dl className="tally">
            <div><dt>Emails moved to Trash</dt><dd>{n(p.activity.trashed)}</dd></div>
            <div><dt>Unsubscribed</dt><dd>{n(p.activity.unsubscribed)}</dd></div>
            {p.activity.sendersBlocked > 0 && <div><dt>Senders blocked</dt><dd>{n(p.activity.sendersBlocked)}</dd></div>}
            {p.activity.aliasesOff > 0 && <div><dt>Aliases turned off</dt><dd>{n(p.activity.aliasesOff)}</dd></div>}
            <div className="tally-time"
              title={`An estimate of doing the same by hand: ${SECONDS.unsubscribe} seconds per unsubscribe, ${SECONDS.trash} seconds per email, ${SECONDS.senderBlock} per blocked sender and ${SECONDS.aliasOff} per alias.`}>
              <dt>Est. time saved</dt><dd>{duration(secondsSaved(p.activity))}</dd>
            </div>
          </dl>
        </>
      )}

      <div className="side-foot">
        {p.busy && (
          <div className="status" role="status">
            <div className="status-text">{p.busy}</div>
            {p.progress && p.progress.total > 0 && (
              <div className="status-sub">
                {p.progress.phase === "update"
                  ? `${(p.progress.done / 1048576).toFixed(1)} of ${(p.progress.total / 1048576).toFixed(1)} MB`
                  : `${p.progress.folder ? `${p.progress.folder}: ` : ""}${n(p.progress.done)} of ${n(p.progress.total)}`}
              </div>
            )}
            <div className={`meter ${pct === null ? "is-indeterminate" : ""}`}>
              <span style={pct === null ? undefined : { width: `${pct}%` }} />
            </div>
            {p.waiting.length > 0 && (
              <div className="queue">
                <div className="queue-head">
                  <span>Up next ({p.waiting.length})</span>
                  <button className="link" onClick={() => p.onCancelWaiting(null)}>Cancel all</button>
                </div>
                <ul>
                  {p.waiting.slice(0, 4).map((j) => (
                    <li key={j.id}>
                      <span title={j.label}>{j.label}</span>
                      <button className="icon-btn" onClick={() => p.onCancelWaiting(j.id)} aria-label={`Cancel: ${j.label}`} title="Cancel this task">
                        <CloseIcon />
                      </button>
                    </li>
                  ))}
                  {p.waiting.length > 4 && <li className="queue-more">and {p.waiting.length - 4} more</li>}
                </ul>
              </div>
            )}
            <p className="queue-note">Keep the app open until this finishes. Closing it cancels what hasn't started.</p>
          </div>
        )}
        <button className="btn btn-quiet btn-block" onClick={p.onSync} disabled={!p.accounts.length || p.scanQueued}>
          <SyncIcon /> Check for new mail
        </button>
        {p.hasResults && (
          <button className="btn btn-quiet btn-block" onClick={p.onShowResults}>Last unsubscribe results</button>
        )}
        {p.update && !p.busy && (
          <div className="update">
            <strong>Version {p.update.version} is available</strong>
            <button className="btn btn-primary btn-small" onClick={p.onInstallUpdate}>Update and restart</button>
          </div>
        )}
        <p className="side-note">{isDesktop ? "Your mail stays on this computer." : "Sample data. The desktop app shows your own mail."}</p>
        <button className="btn btn-quiet btn-block" onClick={p.onSettings}><GearIcon /> Settings</button>
        {p.version && (
          <p className="side-version">
            Version {p.version}
            {!p.update && <button className="link" onClick={p.onCheckUpdate} disabled={!!p.busy}>Check for updates</button>}
          </p>
        )}
      </div>
    </nav>
  );
}
