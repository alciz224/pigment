// Ce que le moteur rend (crates/coeur/src/accueil.rs, crates/synchro/src/ecrans.rs,
// acces::lecture::moi). Les champs gardent les noms du moteur.

export interface Moi {
  nom: string;
  prenom: string;
  identifiant: string;
  ecole: string;
  permissions: string[];
}

export interface EcranVisible {
  code: string;
  titre: string;
  but: string;
}

export interface EspaceVisible {
  code: string;
  titre: string;
  ecrans: EcranVisible[];
}

export interface Carte {
  code: string;
  titre: string;
  nombre: number;
  phrase: string;
  ecran: string;
  importance: "importante" | "normale";
  montant: number | null;
}

export interface Aujourdhui {
  salutation: string;
  /** « 2026-12-24 » */
  date: string;
  annee: string | null;
  cartes: Carte[];
  rien: string;
}
