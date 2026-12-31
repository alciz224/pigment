// Ce que le cloud répond (crates/synchro/src/portail.rs, crates/coeur/src/portail/accueil.rs).

export interface CodeEnvoye {
  demande: string;
  phrase: string;
}

export interface Session {
  jeton: string;
  expire_le: string;
  gardee: boolean;
  /** Session de passage : elle se ferme après tant de minutes sans rien faire. */
  repos_minutes: number | null;
}

export interface Fait {
  genre: string;
  titre: string;
  texte: string;
  detail: string | null;
  ton: "bon" | "attention" | "info" | "neutre";
}

export interface EleveSuivi {
  inscription: string;
  nom_affiche: string;
  classe: string;
  ecole: string;
  situation: string | null;
  faits: Fait[];
  fraicheur: string;
  ancien: boolean;
}

export interface Accueil {
  bonjour: string;
  personne: string;
  phrase: string;
  eleves: EleveSuivi[];
  relier: { titre: string; etapes: string[] } | null;
}

export interface CodeAMontrer {
  court: string;
  phrase: string;
  dessin: { cote: number; trace: string } | null;
}
