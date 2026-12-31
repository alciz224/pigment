//! Un texte en dessin à scanner (D-097 point 11) : l'écran ou la feuille le tracent, sans rien
//! calculer.

/// Des carrés dans une grille de `cote` cases, marge comprise.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Dessin {
    pub cote: usize,
    /// Le tracé SVG.
    pub trace: String,
}

/// Rien si le texte est trop long pour un dessin.
pub fn dessiner(texte: &str) -> Option<Dessin> {
    let q = qrcode::QrCode::new(texte.as_bytes()).ok()?;
    let n = q.width();
    let trace = q
        .to_colors()
        .iter()
        .enumerate()
        .filter(|(_, c)| **c == qrcode::Color::Dark)
        .map(|(i, _)| format!("M{} {}h1v1h-1z", i % n + 2, i / n + 2))
        .collect();
    Some(Dessin { cote: n + 4, trace })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_dessin_tient_dans_sa_grille() {
        let d = dessiner("pigment:192.168.1.10:8080/ABCD2345").expect("dessin");
        assert!(d.cote >= 25 && d.trace.starts_with("M2 2h1"));
    }
}
