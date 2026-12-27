/** Marcador de «A continuación»: relleno si el juego está en ella. */
export function BookmarkIcon({ on }: { on: boolean }) {
  return (
    <svg className="bookmark" viewBox="0 0 24 24" width="16" height="16" aria-hidden="true">
      <path
        d="M6 3h12a1 1 0 0 1 1 1v17l-7-5-7 5V4a1 1 0 0 1 1-1z"
        fill={on ? "currentColor" : "none"}
        stroke="currentColor"
        strokeWidth="2"
        strokeLinejoin="round"
      />
    </svg>
  );
}
