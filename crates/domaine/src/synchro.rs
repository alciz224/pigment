//! Que faire d'une ligne reçue par la synchronisation (section 11 de la référence, D37, D38 ;
//! D-024 point 5). Sans base : seulement les versions en présence et la nature de la table.

/// Les tables où une résolution automatique serait une faute : elles décident d'une
/// scolarité ou d'une somme d'argent (D38, étendue par D70 et D123). Les tables de paiement
/// et de sanction viendront avec T5 et T7.
pub const TABLES_SENSIBLES: &[&str] = &[
    "note",
    "evaluation",
    "inscription",
    "decision_fin_annee",
    "paiement",
    "paiement_ligne",
    "sanction",
];

pub fn est_sensible(table: &str) -> bool {
    TABLES_SENSIBLES.contains(&table)
}

/// L'issue d'une ligne reçue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Issue {
    /// Inconnue ici : recopiée.
    Creer,
    /// Plus récente que la nôtre : recopiée par-dessus.
    Remplacer,
    /// Même version, même contenu : c'est un lot renvoyé, rien à faire.
    Ignorer,
    /// Table ordinaire en retard ou divergente : la reçue gagne, l'ancienne est gardée
    /// dans `conflit_sync` pour contrôle.
    RemplacerAvecTrace,
    /// Table sensible en retard ou divergente : refusée, en attente d'un directeur ou d'un
    /// censeur ; le récepteur garde ce qu'il a.
    Refuser,
}

/// `locale` : la version du récepteur, vide si la ligne est inconnue ; `meme_contenu` : les
/// colonnes reçues disent exactement ce que le récepteur a.
///
/// **[ADAPTATION]** (D-024) : une version plus haute est toujours prise, même par saut ;
/// l'émetteur, seul écrivain de la ligne, l'a modifiée plusieurs fois entre deux envois. La
/// référence n'acceptait sur une table sensible que la version suivante immédiate.
pub fn decider(table: &str, recue: i64, locale: Option<i64>, meme_contenu: bool) -> Issue {
    let Some(locale) = locale else {
        return Issue::Creer;
    };
    // Même contenu, pas plus récente : un lot renvoyé, ou notre propre état déjà plus
    // avancé en version ; rien ne change.
    if meme_contenu && recue <= locale {
        return Issue::Ignorer;
    }
    if recue > locale {
        return Issue::Remplacer;
    }
    if est_sensible(table) {
        Issue::Refuser
    } else {
        Issue::RemplacerAvecTrace
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decisions() {
        assert_eq!(decider("note", 3, None, false), Issue::Creer);
        // Un lot renvoyé : rien, sensible ou non.
        assert_eq!(decider("note", 3, Some(3), true), Issue::Ignorer);
        assert_eq!(decider("salle", 3, Some(3), true), Issue::Ignorer);
        // Plus récente, même par saut.
        assert_eq!(decider("note", 7, Some(3), false), Issue::Remplacer);
        assert_eq!(decider("salle", 4, Some(3), false), Issue::Remplacer);
        // En retard, ou même version et autre contenu.
        assert_eq!(decider("note", 2, Some(3), false), Issue::Refuser);
        assert_eq!(decider("inscription", 3, Some(3), false), Issue::Refuser);
        assert_eq!(
            decider("salle", 2, Some(3), false),
            Issue::RemplacerAvecTrace
        );
        assert_eq!(
            decider("salle", 3, Some(3), false),
            Issue::RemplacerAvecTrace
        );
        // En retard au même contenu : rien ne change.
        assert_eq!(decider("note", 2, Some(3), true), Issue::Ignorer);
    }
}
