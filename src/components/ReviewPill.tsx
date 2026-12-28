import { stepText, useReview } from "../review";

/** Progreso de «Revisar todo» en la barra superior, para seguirlo desde cualquier pantalla. */
export default function ReviewPill({ onOpen }: { onOpen: () => void }) {
  const { current, step } = useReview();
  if (!current) return null;
  // Cuántos lleva de este paso, no un porcentaje: cada paso empieza de cero y parecería que retrocede.
  const text = `${current.label} · ${stepText(step)}`;
  return (
    <button className="review-pill" onClick={onOpen} title={text}>
      <span className="spinner" aria-hidden />
      <span className="review-pill-text">{text}</span>
    </button>
  );
}
