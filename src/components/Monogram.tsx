import type { CSSProperties } from "react";
import { hue } from "../lib/format";

export function Monogram({ name, domain, large }: { name: string; domain: string; large?: boolean }) {
  return (
    <span className={`mono ${large ? "mono-lg" : ""}`} style={{ "--h": hue(domain) } as CSSProperties} aria-hidden="true">
      {name.slice(0, 1).toUpperCase()}
    </span>
  );
}
