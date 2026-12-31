// Ce que le cloud répond (crates/synchro/src/portail.rs, crates/coeur/src/portail/).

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

/** crates/coeur/src/portail/dossier.rs */
export interface Dossier {
  nom_affiche: string;
  classe: string;
  ecole: string;
  situation: string | null;
  rubriques: Fait[];
  annees: { inscription: string; titre: string; ecole: string; detail: string | null }[];
  fraicheur: string;
  ancien: boolean;
}

export interface LignePage {
  heures: [string, string] | null;
  titre: string;
  detail: string | null;
  mot: string | null;
  valeur: string | null;
  sous_valeur: string | null;
  etat: string | null;
  ton: Fait["ton"];
  barree: boolean;
  ouvre: { page: string; choix: string } | null;
}

export interface PageDossier {
  titre: string;
  eleve: string;
  classe: string;
  /** Le code se renvoie tel quel ; il ne se montre pas. */
  choix: { code: string; libelle: string; actif: boolean }[];
  phrase: string | null;
  chiffres: { titre: string; valeur: string; detail: string | null; ton: Fait["ton"] }[];
  groupes: { titre: string; detail: string | null; texte: string | null; lignes: LignePage[] }[];
  vide: string | null;
  remarque: string | null;
  fraicheur: string;
  ancien: boolean;
}

export interface CodeAMontrer {
  court: string;
  phrase: string;
  dessin: { cote: number; trace: string } | null;
}
