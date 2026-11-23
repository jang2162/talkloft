import { ICONS, type IconName } from "./iconPaths";

/** SVG 아이콘. 뜻은 곁의 글자나 단추의 `aria-label` 이 전하므로 그림 자체는 읽지 않게 숨긴다. */
export function Icon({ name, className }: { name: IconName; className?: string }) {
  return (
    <svg className={className ? `icon ${className}` : "icon"} viewBox="0 0 24 24" aria-hidden="true" focusable="false">
      {ICONS[name].map((shape, i) =>
        "path" in shape ? (
          <path key={i} d={shape.path} />
        ) : "circle" in shape ? (
          <circle key={i} cx={shape.circle[0]} cy={shape.circle[1]} r={shape.circle[2]} />
        ) : (
          <rect key={i} x={shape.rect[0]} y={shape.rect[1]} width={shape.rect[2]} height={shape.rect[3]} rx={shape.rect[4]} />
        ),
      )}
    </svg>
  );
}
