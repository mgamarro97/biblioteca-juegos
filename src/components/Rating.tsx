import { formatRating, Game, openExternal, ratingOf, Wish } from "../api";

const TITLES: Record<string, string> = {
  IGDB: "Nota media de la prensa y los usuarios de IGDB",
  IMDb: "Nota media de los usuarios de IMDb",
  TMDB: "Nota media de los usuarios de TMDB",
};

const count = (n: number) => n.toLocaleString("es-ES");

/** Nota de un título en su ficha y, en juegos, qué parte de las reseñas de Steam son positivas. Van
 * aparte porque no miden lo mismo: un 95 % de positivas no es un 9,5. */
export default function Rating({ item }: { item: Game | Wish }) {
  const { rating, source, votes } = ratingOf(item);
  const text = formatRating(rating);
  const positive = item.kind === "juego" ? item.scores?.steamPositive : null;
  const imdbId = source === "IMDb" ? item.scores?.imdbId : null;
  if (!text && positive == null) return null;
  return (
    <span className="ratings">
      {text && (
        <span className="rating" title={TITLES[source]}>
          <span aria-hidden="true">★</span> {text}
          <small>
            {" "}
            / 10 ·{" "}
            {imdbId ? (
              <a
                href="#"
                title="Ver en IMDb"
                onClick={(e) => {
                  e.preventDefault();
                  void openExternal(`https://www.imdb.com/title/${imdbId}/`);
                }}
              >
                IMDb
              </a>
            ) : (
              source
            )}
            {votes != null && ` · ${count(votes)} votos`}
          </small>
        </span>
      )}
      {positive != null && (
        <span className="rating steam" title="Reseñas positivas de los usuarios de Steam">
          <span aria-hidden="true">👍</span> {positive} %
          <small> en Steam{item.scores?.steamReviews != null && ` · ${count(item.scores.steamReviews)} reseñas`}</small>
        </span>
      )}
    </span>
  );
}
