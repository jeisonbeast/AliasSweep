import { useEffect, useState } from "react";
import type { Account, Activity, HibpInfo, Progress, SlInstance, UpdateInfo } from "../lib/types";
import { duration, n, SECONDS, secondsSaved } from "../lib/format";
import { isDesktop } from "../lib/api";
import { CloseIcon, GearIcon, ListIcon, InboxIcon, MaskIcon, PlusIcon, ShieldIcon, StackIcon, SyncIcon } from "./Icons";

interface Props {
  accounts: Account[];
  instances: SlInstance[];
  selected: number | null;
  busy: string | null;
  progress: Progress | null;
  startedAt: number;
  stopping: boolean;
  onStop: () => void;
  waiting: { id: number; label: string }[];
  onCancelWaiting: (id: number | null) => void;
  scanQueued: boolean;
  onSettings: () => void;
  hasResults: boolean;
  onShowResults: () => void;
  onSelect: (id: number | null) => void;
  onEditAccount: (a: Account | null) => void;
  onSimpleLogin: () => void;
  /** Tasks running alongside the main one: alias-service work, and the breach check. */
  others: { lane: "background" | "aliases"; label: string; stopping: boolean; progress: Progress | null }[];
  onStopOther: (lane: "background" | "aliases") => void;
  /** Breach checking: where it stands, and opening its dialog. */
  hibp: HibpInfo | null;
  onHibp: () => void;
  onSync: () => void;
  version: string;
  activity: Activity | null;
  update: UpdateInfo | null;
  onCheckUpdate: () => void;
  onInstallUpdate: () => void;
  onWhatsNew: () => void;
  hideStats: boolean;
}

/** One line saying how far the current task has got. */
function describe(pr: Progress | null): string {
  if (!pr) return "Starting";
  if (pr.phase === "folders") return "Reading the folder list";
  if (pr.phase === "folder") return `Folder ${n(pr.done + 1)} of ${n(pr.total)}: ${pr.folder}`;
  if (pr.total <= 0) return "Working";
  if (pr.phase === "sizes") return `Measuring ${pr.folder}: ${n(pr.done)} of ${n(pr.total)}`;
  // A move that is waiting on the server says what it is waiting for; the bar still shows how far it got.
  if (pr.phase === "delete-wait") return pr.folder;
  if (pr.phase === "breaches") return `${n(pr.done)} of ${n(pr.total)} addresses`;
  if (pr.phase === "update") return `${(pr.done / 1048576).toFixed(1)} of ${(pr.total / 1048576).toFixed(1)} MB`;
  return `${n(pr.done)} of ${n(pr.total)}${pr.folder ? ` in ${pr.folder}` : ""}`;
}

/** "0:42" or "12:05": how long the current task has been going. */
function useElapsed(startedAt: number): string {
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    if (!startedAt) return;
    setNow(Date.now());
    const t = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(t);
  }, [startedAt]);
  const s = Math.max(0, Math.floor((now - startedAt) / 1000));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

export function Sidebar(p: Props) {
  const elapsed = useElapsed(p.startedAt);
  const pct = p.progress && p.progress.total > 0 ? Math.round((p.progress.done / p.progress.total) * 100) : null;
  return (
    <nav className="sidebar" aria-label="Mailboxes">
      <div className="brand">
        <span className="brand-mark" aria-hidden="true" />
        AliasSweep
      </div>

      <div className="side-scroll">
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

      <h2 className="side-heading">Breaches</h2>
      <button className="side-item" onClick={p.onHibp}
        title="Mark services that had a data breach, and check your addresses">
        <ShieldIcon /> <span className="side-label">Have I Been Pwned</span>
        {p.hibp && p.hibp.breached > 0 && <span className="side-count side-count-warn">{n(p.hibp.breached)}</span>}
      </button>

      {!p.hideStats && p.activity && secondsSaved(p.activity) > 0 && (
        <>
          <h2 className="side-heading">Your cleanup so far</h2>
          <dl className="tally">
            <div><dt>Emails moved to Trash</dt><dd>{n(p.activity.trashed)}</dd></div>
            <div><dt>Unsubscribed</dt><dd>{n(p.activity.unsubscribed)}</dd></div>
            {p.activity.sendersBlocked > 0 && <div><dt>Senders blocked</dt><dd>{n(p.activity.sendersBlocked)}</dd></div>}
            {p.activity.aliasesOff > 0 && <div><dt>Aliases turned off</dt><dd>{n(p.activity.aliasesOff)}</dd></div>}
            {p.activity.aliasesDeleted > 0 && <div><dt>Aliases deleted</dt><dd>{n(p.activity.aliasesDeleted)}</dd></div>}
            <div className="tally-time"
              title={`An estimate of doing the same by hand: ${SECONDS.unsubscribe} seconds per unsubscribe, ${SECONDS.trash} seconds per email, ${SECONDS.senderBlock} per blocked sender and ${SECONDS.aliasOff} per alias.`}>
              <dt>Est. time saved</dt><dd>{duration(secondsSaved(p.activity))}</dd>
            </div>
          </dl>
        </>
      )}

      </div>

      <div className="side-foot">
        {p.busy && (
          <div className="status" role="status">
            <div className="status-top">
              <div className="status-text" title={p.busy}>{p.stopping ? "Stopping" : p.busy}</div>
              <button className="btn btn-small" onClick={p.onStop} disabled={p.stopping}
                title="Stop this task. What it already did stays done, and the next task starts.">
                Stop
              </button>
            </div>
            <div className="status-sub">
              <span className="status-count" title={p.progress?.folder || undefined}>{describe(p.progress)}</span>
              <span className="status-time">{elapsed}</span>
            </div>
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
            <p className="queue-note">Close the app and it offers to carry on next time.</p>
          </div>
        )}
        {p.others.map((o) => {
          const share = o.progress && o.progress.total > 0 ? Math.round((o.progress.done / o.progress.total) * 100) : null;
          return (
            <div key={o.lane} className="status status-bg" role="status">
              <div className="status-top">
                <div className="status-text" title={o.label}>{o.stopping ? "Stopping" : o.label}</div>
                <button className="btn btn-small" onClick={() => p.onStopOther(o.lane)} disabled={o.stopping}
                  title="Stop this task. What it already did stays done.">
                  Stop
                </button>
              </div>
              <div className="status-sub">
                <span className="status-count">{describe(o.progress)}</span>
              </div>
              <div className={`meter ${share === null ? "is-indeterminate" : ""}`}>
                <span style={share === null ? undefined : { width: `${share}%` }} />
              </div>
            </div>
          );
        })}
        <button className="btn btn-quiet btn-block" onClick={p.onSync} disabled={!p.accounts.length || p.scanQueued}>
          <SyncIcon /> Check for new mail
        </button>
        {p.hasResults && (
          <button className="btn btn-quiet btn-block" onClick={p.onShowResults}><ListIcon /> Last unsubscribe results</button>
        )}
        <button className="btn btn-quiet btn-block" onClick={p.onSettings}><GearIcon /> Settings</button>
        {p.update && !p.busy && (
          <div className="update">
            <strong>Version {p.update.version} is available</strong>
            <div className="update-actions">
              <button className="btn btn-primary btn-small" onClick={p.onInstallUpdate}>Update and restart</button>
              {p.update.notes.trim() && <button className="link" onClick={p.onWhatsNew}>What's new</button>}
            </div>
          </div>
        )}
        <div className="side-meta">
          <p className="side-note">{isDesktop ? "Your mail stays on this computer." : "Sample data, not your mail."}</p>
          {p.version && (
            <p className="side-version">
              <span>
                Version {p.version.split("-")[0]}
                {p.version.includes("-") && <span className="tag tag-alias tag-inline" title={p.version}>Beta {p.version.split(".").pop()}</span>}
              </span>
              {!p.update && <button className="link" onClick={p.onCheckUpdate} disabled={!!p.busy}>Check for updates</button>}
            </p>
          )}
        </div>
      </div>
    </nav>
  );
}
