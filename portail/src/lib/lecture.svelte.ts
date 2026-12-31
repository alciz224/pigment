// Ce qu'un écran lit du cloud. Une page déjà lue se montre tout de suite, puis se relit : sur un
// réseau lent, revenir en arrière n'attend pas. Tout reste en mémoire, jamais dans le navigateur,
// et s'efface dès que la session se ferme (un poste partagé ne montre rien au suivant).
import { untrack } from "svelte";
import { lire, phrase, sansReseau, type Refus } from "./session.svelte";

let garde = new Map<string, unknown>();
// Une réponse demandée avant la sortie arrive parfois après : elle va dans l'ancienne mémoire.
export const oublierLesLectures = () => (garde = new Map());

const VIEUX = 5 * 60_000;

export class Lecture<T> {
  donnees = $state.raw<T | null>(null);
  refus = $state("");
  coupe = $state(false);
  charge = $state(true);
  #chemin: () => string;
  #lu = 0;
  #tour = 0;

  /** À créer avec l'écran ; relue si le chemin change, ou si l'on rouvre le téléphone plus tard. */
  constructor(chemin: () => string) {
    this.#chemin = chemin;
    $effect(() => {
      const c = chemin();
      untrack(() => {
        this.donnees = (garde.get(c) as T | undefined) ?? this.donnees;
        void this.charger();
      });
    });
    $effect(() => {
      const revoir = () => {
        if (!document.hidden && Date.now() - this.#lu > VIEUX && !this.charge) void this.charger();
      };
      document.addEventListener("visibilitychange", revoir);
      return () => document.removeEventListener("visibilitychange", revoir);
    });
  }

  charger = async () => {
    const c = this.#chemin();
    const memoire = garde;
    const tour = ++this.#tour;
    this.charge = true;
    try {
      const lu = await lire<T>(c);
      memoire.set(c, lu);
      if (tour !== this.#tour) return;
      this.donnees = lu;
      this.refus = "";
      this.coupe = false;
      this.#lu = Date.now();
    } catch (e) {
      const statut = (e as Refus).statut;
      // L'école a refermé cette page : ce qu'on en avait lu s'efface aussi.
      const ferme = statut >= 400 && statut < 500;
      if (ferme) memoire.delete(c);
      if (tour !== this.#tour) return;
      if (ferme) this.donnees = null;
      this.refus = phrase(e);
      this.coupe = sansReseau(e);
    } finally {
      if (tour === this.#tour) this.charge = false;
    }
  };
}
