import { useEffect, useMemo, useRef, useState } from "react";
import type { ServiceSummary, Stats } from "../lib/types";
import { day, n, plural } from "../lib/format";
import { Monogram } from "./Monogram";
import { SearchIcon } from "./Icons";

export type Filter = "all" | "multi" | "unsub";
export type Sort = "mail" | "aliases" | "recent" | "name";

interface Props {
  services: ServiceSummary[];
  stats: Stats | null;
  search: string;
  selected: string | null;
  checked: Set<string>;
  onSearch: (s: string) => void;
  onSelect: (domain: string) => void;
  onCheck: (domains: string[], on: boolean) => void;
  onUnsubscribeChecked: () => void;
  onDeleteChecked: () => void;
}

const PAGE = 150;

export function ServiceList(p: Props) {
  const [filter, setFilter] = useState<Filter>("all");
  const [sort, setSort] = useState<Sort>("mail");
  const [shown, setShown] = useState(PAGE);
  const searchRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "f") {
        e.preventDefault();
        searchRef.current?.focus();
        searchRef.current?.select();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const rows = useMemo(() => {
    const list = p.services.filter((s) =>
      filter === "multi" ? s.aliases > 1 : filter === "unsub" ? s.canUnsubscribe && s.unsubscribedAliases < s.aliases : true,
    );
    const by: Record<Sort, (a: ServiceSummary, b: ServiceSummary) => number> = {
      mail: (a, b) => b.messages - a.messages,
      aliases: (a, b) => b.aliases - a.aliases || b.messages - a.messages,
      recent: (a, b) => b.lastDate - a.lastDate,
      name: (a, b) => a.name.localeCompare(b.name),
    };
    return [...list].sort(by[sort]);
  }, [p.services, filter, sort]);

  useEffect(() => setShown(PAGE), [filter, sort, p.search]);

  const peak = Math.max(1, ...rows.map((r) => r.messages));
  const visible = rows.slice(0, shown);
  const allChecked = rows.length > 0 && rows.every((r) => p.checked.has(r.domain));
  const multi = p.services.filter((s) => s.aliases > 1).length;

  return (
    <section className="list-pane" aria-label="Services">
      <header className="list-head">
        <label className="search">
          <SearchIcon />
          <input ref={searchRef} type="search" value={p.search} placeholder="Search services or aliases"
            onChange={(e) => p.onSearch(e.target.value)} aria-label="Search services or aliases" />
        </label>
        <div className="list-tools">
          <div className="segmented" role="group" aria-label="Show">
            <button className={filter === "all" ? "is-on" : ""} onClick={() => setFilter("all")}>All</button>
            <button className={filter === "multi" ? "is-on" : ""} onClick={() => setFilter("multi")}>
              Several aliases{multi ? <span className="seg-count">{n(multi)}</span> : null}
            </button>
            <button className={filter === "unsub" ? "is-on" : ""} onClick={() => setFilter("unsub")}>Can unsubscribe</button>
          </div>
          <select className="select" value={sort} onChange={(e) => setSort(e.target.value as Sort)} aria-label="Sort by">
            <option value="mail">Most mail</option>
            <option value="aliases">Most aliases</option>
            <option value="recent">Most recent</option>
            <option value="name">Name</option>
          </select>
        </div>
      </header>

      <div className="list-summary">
        <label className="check" title="Select all shown">
          <input type="checkbox" checked={allChecked} disabled={!rows.length}
            onChange={(e) => p.onCheck(rows.map((r) => r.domain), e.target.checked)} aria-label="Select all shown" />
        </label>
        {p.stats && (
          <span>
            {plural(p.stats.messages, "email")} from {plural(p.stats.services, "service")}, sent
            to {plural(p.stats.aliases, "address", "addresses")}
          </span>
        )}
      </div>

      <ul className="rows">
        {visible.map((s) => {
          const done = s.unsubscribedAliases >= s.aliases && s.aliases > 0;
          return (
            <li key={s.domain} className={`row ${p.selected === s.domain ? "is-selected" : ""}`}>
              <label className="check" onClick={(e) => e.stopPropagation()}>
                <input type="checkbox" checked={p.checked.has(s.domain)}
                  onChange={(e) => p.onCheck([s.domain], e.target.checked)} aria-label={`Select ${s.name}`} />
              </label>
              <button className="row-main" onClick={() => p.onSelect(s.domain)}>
                <Monogram name={s.name} domain={s.domain} />
                <span className="row-text">
                  <span className="row-name">
                    {s.name}
                    {s.aliases > 1 && <span className="tag tag-alias">{s.aliases} aliases</span>}
                    {done && <span className="tag tag-done">Unsubscribed</span>}
                  </span>
                  <span className="row-sub">{s.domain}, last {day(s.lastDate, true)}</span>
                </span>
                <span className="row-count">
                  {n(s.messages)}
                  <span className="bar"><span style={{ width: `${Math.max(3, (s.messages / peak) * 100)}%` }} /></span>
                </span>
              </button>
            </li>
          );
        })}
        {rows.length > shown && (
          <li className="more">
            <button className="btn btn-quiet" onClick={() => setShown(shown + PAGE)}>
              Show {n(Math.min(PAGE, rows.length - shown))} more
            </button>
          </li>
        )}
        {!rows.length && (
          <li className="empty-rows">
            {p.search ? `Nothing matches "${p.search}".` : "No services here yet. Check for new mail to fill this list."}
          </li>
        )}
      </ul>

      {p.checked.size > 0 && (
        <div className="bulk" role="region" aria-label="Selection">
          <span className="bulk-count">{plural(p.checked.size, "service")} selected</span>
          <button className="btn" onClick={p.onUnsubscribeChecked}>Unsubscribe</button>
          <button className="btn btn-danger" onClick={p.onDeleteChecked}>Move to Trash</button>
          <button className="btn btn-quiet" onClick={() => p.onCheck([...p.checked], false)}>Clear</button>
        </div>
      )}
    </section>
  );
}
