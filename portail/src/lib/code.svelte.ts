// Le code montré reste le même tant que la personne est connectée : en demander un autre
// ferait refuser celui que l'école vient de recopier.
import { lire } from "./session.svelte";
import type { CodeAMontrer } from "./types";

export const montre = $state<{ code: CodeAMontrer | null }>({ code: null });
export async function demanderUnCode() {
  montre.code = await lire<CodeAMontrer>("/portail/code-liaison");
}
export const oublierLeCode = () => (montre.code = null);
