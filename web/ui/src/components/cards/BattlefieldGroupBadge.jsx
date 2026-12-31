import '../board/combat-stack-counter.css';

export default function BattlefieldGroupBadge({ count }) {
  const size = Number(count);
  if (!Number.isFinite(size) || size < 4) return null;

  return <span className="battlefield-group-badge">×{size}</span>;
}
