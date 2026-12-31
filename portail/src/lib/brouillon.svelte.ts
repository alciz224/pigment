// Ce qu'on a commencé à écrire à l'école : revenir en arrière ou perdre le réseau ne l'efface pas.
// En mémoire seulement, et oublié dès que la session se ferme : la personne suivante ne le voit pas.
export interface Brouillon {
  /** Prise au formulaire au premier envoi, gardée pour les suivants : renvoyer ne fait pas de doublon. */
  cle: string;
  motif: string;
  telephone: string;
  texte: string;
}

let gardes = new Map<string, Brouillon>();
export const oublierLesBrouillons = () => (gardes = new Map());
export const jeter = (quoi: string) => void gardes.delete(quoi);

export function brouillon(quoi: string): Brouillon {
  const deja = gardes.get(quoi);
  if (deja) return deja;
  const neuf = $state<Brouillon>({ cle: "", motif: "", telephone: "", texte: "" });
  gardes.set(quoi, neuf);
  return neuf;
}
