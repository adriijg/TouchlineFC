import { useState } from "react";
import type { AssetsStatus } from "../types/career";
import { getCrestUrl, getInitials } from "../utils/media";

// Escudo del equipo desde los assets del proyecto (crest/l<ea_team_id>.png).
// Sin asset real, fallback visual con iniciales y color estable por nombre:
// nunca se inventa un escudo oficial.
function hueFromName(name: string): number {
  let h = 0;
  for (let i = 0; i < name.length; i++) h = (h * 31 + name.charCodeAt(i)) % 360;
  return h;
}

export function TeamCrest({
  assets,
  teamId,
  name,
  size = 34,
}: {
  assets: AssetsStatus | null;
  teamId: number | null | undefined;
  name: string;
  size?: number;
}) {
  const [failed, setFailed] = useState(false);
  const url = failed ? null : getCrestUrl(assets, teamId);
  if (url) {
    return (
      <img
        src={url}
        alt={`Escudo de ${name}`}
        className="team-crest"
        style={{ width: size, height: size }}
        onError={() => setFailed(true)}
      />
    );
  }
  const hue = hueFromName(name || "FC");
  return (
    <span
      className="team-crest-fallback"
      style={{
        width: size,
        height: size,
        fontSize: Math.max(10, size * 0.34),
        background: `linear-gradient(145deg, hsl(${hue} 65% 32%), hsl(${(hue + 40) % 360} 70% 18%))`,
      }}
      title={name}
      aria-label={`Escudo de ${name} (sin asset)`}
    >
      {getInitials(name)}
    </span>
  );
}
