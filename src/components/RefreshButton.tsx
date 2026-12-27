/** Dos flechas en círculo: «Actualizar todo». También va dentro de los avisos que piden pulsarlo. */
export function RefreshIcon() {
  return (
    <svg className="refresh-icon" viewBox="0 0 24 24" role="img" aria-label="Actualizar todo">
      <path d="M20 11a8 8 0 0 0-14.3-4L4 9M4 4v5h5M4 13a8 8 0 0 0 14.3 4L20 15M20 20v-5h-5" />
    </svg>
  );
}

/** Botón de la esquina de la ficha que vuelve a buscar todos sus datos. Gira mientras busca. */
export default function RefreshButton({ busy, onClick }: { busy: boolean; onClick: () => void }) {
  return (
    <button
      className={`refresh-corner${busy ? " busy" : ""}`}
      onClick={onClick}
      disabled={busy}
      title={busy ? "Actualizando…" : "Actualizar todo: ficha, nota, portada, dónde verlo, tráiler y fecha de salida"}
      aria-label={busy ? "Actualizando" : "Actualizar todo"}
    >
      <RefreshIcon />
    </button>
  );
}
