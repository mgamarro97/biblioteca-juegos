//! Tipos de elemento: juegos, series y películas.
//!
//! El tipo se deduce de la plataforma, así no hace falta guardarlo aparte:
//! - Tiendas (steam, gog…), "manual" (juegos del Excel) y "propio_juego": juegos.
//! - "manual_serie" (Excel) y "propio_serie" (añadidas a mano): series.
//! - "manual_pelicula" (Excel) y "propio_pelicula" (añadidas a mano): películas.

pub const GAME: &str = "juego";
pub const SERIES: &str = "serie";
pub const MOVIE: &str = "pelicula";
pub const ALL: &[&str] = &[GAME, SERIES, MOVIE];

pub fn kind_of(platform: &str) -> &'static str {
    if platform.ends_with("_serie") {
        SERIES
    } else if platform.ends_with("_pelicula") {
        MOVIE
    } else {
        GAME
    }
}

/// Plataforma de los elementos importados del Excel.
pub fn excel_platform(kind: &str) -> &'static str {
    match kind {
        SERIES => "manual_serie",
        MOVIE => "manual_pelicula",
        _ => "manual",
    }
}

pub fn is_excel_platform(platform: &str) -> bool {
    ALL.iter().any(|k| excel_platform(k) == platform)
}

/// Plataforma de los elementos añadidos a mano desde la app (biblioteca o deseados).
pub fn own_platform(kind: &str) -> &'static str {
    match kind {
        SERIES => "propio_serie",
        MOVIE => "propio_pelicula",
        _ => "propio_juego",
    }
}

/// Elementos que no vienen de una tienda (Excel o a mano).
pub fn is_local_platform(platform: &str) -> bool {
    is_excel_platform(platform) || platform.starts_with("propio_")
}

/// Tiendas que solo venden juegos de PC. Xbox no está: mezcla los de la consola con los de Game Pass en PC.
pub fn is_pc_store(platform: &str) -> bool {
    matches!(
        platform,
        "steam" | "epic" | "gog" | "battlenet" | "ea" | "ubisoft"
    )
}

pub fn validate(kind: &str) -> Result<&'static str, crate::error::AppError> {
    ALL.iter()
        .find(|k| **k == kind)
        .copied()
        .ok_or_else(|| crate::error::AppError::Invalid(format!("Tipo desconocido: {kind}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_from_platforms() {
        assert_eq!(kind_of("steam"), GAME);
        assert_eq!(kind_of("manual"), GAME);
        assert_eq!(kind_of("propio_juego"), GAME);
        assert_eq!(kind_of("manual_serie"), SERIES);
        assert_eq!(kind_of("propio_pelicula"), MOVIE);
        for k in ALL {
            assert_eq!(kind_of(excel_platform(k)), *k);
            assert_eq!(kind_of(own_platform(k)), *k);
        }
        assert!(is_excel_platform("manual_serie"));
        assert!(!is_excel_platform("propio_serie"));
        assert!(is_local_platform("propio_serie"));
        assert!(!is_local_platform("steam"));
        assert!(is_pc_store("steam") && is_pc_store("ubisoft"));
        assert!(!is_pc_store("psn") && !is_pc_store("xbox") && !is_pc_store("manual"));
        assert!(validate("libro").is_err());
    }
}
