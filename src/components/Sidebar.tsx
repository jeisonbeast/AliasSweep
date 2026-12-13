import type { Account, Progress, SlInstance } from "../lib/types";
import { n } from "../lib/format";
import { isDesktop } from "../lib/api";
import { GearIcon, InboxIcon, MaskIcon, PlusIcon, StackIcon, SyncIcon } from "./Icons";

interface Props {
  accounts: Account[];
  instances: SlInstance[];
  selected: number | null;
  busy: string | null;
  progress: Progress | null;
  onSelect: (id: number | null) => void;
  onEditAccount: (a: Account | null) => void;
  onSimpleLogin: () => void;
  onSync: () => void;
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

      <h2 className="side-heading">SimpleLogin</h2>
      {p.instances.map((i) => (
        <button key={i.id} className="side-item" onClick={p.onSimpleLogin} title={i.baseUrl}>
          <MaskIcon /> <span className="side-label">{i.name}</span>
          <span className="side-count">{n(i.aliases)}</span>
        </button>
      ))}
      <button className="side-item side-add" onClick={p.onSimpleLogin}>
        <PlusIcon /> <span className="side-label">{p.instances.length ? "Manage" : "Link SimpleLogin"}</span>
      </button>

      <div className="side-foot">
        {p.busy ? (
          <div className="status" role="status">
            <div className="status-text">{p.busy}</div>
            {p.progress && p.progress.total > 0 && (
              <div className="status-sub">
                {p.progress.folder ? `${p.progress.folder}: ` : ""}{n(p.progress.done)} of {n(p.progress.total)}
              </div>
            )}
            <div className={`meter ${pct === null ? "is-indeterminate" : ""}`}>
              <span style={pct === null ? undefined : { width: `${pct}%` }} />
            </div>
          </div>
        ) : (
          <button className="btn btn-quiet btn-block" onClick={p.onSync} disabled={!p.accounts.length}>
            <SyncIcon /> Check for new mail
          </button>
        )}
        <p className="side-note">{isDesktop ? "Everything stays on this computer." : "Sample data. The desktop app shows your own mail."}</p>
      </div>
    </nav>
  );
}
